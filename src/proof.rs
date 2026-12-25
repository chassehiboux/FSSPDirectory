use crate::{data::Row, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    io::{Read, Write},
    process::{Command, Stdio},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    platform::windows::WindowBuilderExtWindows,
    window::WindowBuilder,
};
use wry::{http::Response, WebViewBuilder};

#[link(name = "user32")]
extern "system" {
    fn GetActiveWindow() -> isize;
    fn MonitorFromWindow(hwnd: isize, flags: u32) -> isize;
    fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    fn GetDpiForWindow(hwnd: isize) -> u32;
    fn MessageBoxW(owner: isize, text: *const u16, title: *const u16, flags: u32) -> i32;
}
#[repr(C)]
#[derive(Default)]
struct MonitorInfo {
    size: u32,
    screen: [i32; 4],
    work: [i32; 4],
    flags: u32,
}

fn fit_order_window(builder: WindowBuilder, owner: isize) -> WindowBuilder {
    use tao::dpi::{PhysicalPosition, PhysicalSize};
    let mut info = MonitorInfo {
        size: std::mem::size_of::<MonitorInfo>() as u32,
        ..Default::default()
    };
    let monitor = unsafe { MonitorFromWindow(owner, 2) };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return builder.with_inner_size(LogicalSize::new(610., 890.));
    }
    let [left, top, right, bottom] = info.work;
    let scale = unsafe { GetDpiForWindow(owner) }.max(96) as f64 / 96.;
    let height = ((bottom - top) as f64 - 70. * scale).max(1.);
    let width = (((height - 132. * scale) * 595. / 842.) + 42. * scale)
        .max(438. * scale)
        .min(((right - left) as f64 - 32. * scale).max(1.));
    builder
        .with_inner_size(PhysicalSize::new(width as u32, height as u32))
        .with_position(PhysicalPosition::new(
            left + ((right - left - width as i32) / 2),
            top + (12. * scale) as i32,
        ))
}

pub fn error(msg: &str) {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe {
        MessageBoxW(
            0,
            wide(msg).as_ptr(),
            wide("Проверка источника").as_ptr(),
            16,
        );
    }
}
fn key(row: &Row) -> String {
    format!(
        "{:x}",
        Sha256::digest(
            [&row.city, &row.street, &row.house, &row.osp]
                .map(String::as_str)
                .join("\n")
                .as_bytes()
        )
    )
}
pub fn open(rows: &[Row], index: usize) -> Result<()> {
    let r = &rows[index];
    let value = if r.order {
        let occurrence = rows[..index]
            .iter()
            .filter(|v| {
                v.order
                    && v.city == r.city
                    && v.street == r.street
                    && v.house == r.house
                    && v.osp == r.osp
            })
            .count();
        json!({"title":format!("{} · {}",r.name(),r.service),"key":key(r),"occurrence":occurrence})
    } else {
        json!([r.region, r.city, r.street, r.house])
    };
    let owner = unsafe { GetActiveWindow() };
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--proof", &owner.to_string()])
        .stdin(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or("Не удалось открыть окно")?
        .write_all(&serde_json::to_vec(&value)?)?;
    Ok(())
}
fn inflate(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(b)
        .read_to_end(&mut out)
        .expect("PDF.js");
    out
}
pub fn run(owner: isize) -> Result<()> {
    let value: Value = serde_json::from_reader(std::io::stdin().take(100000))?;
    let event_loop = EventLoop::new();
    let mut window = WindowBuilder::new()
        .with_title(if value.is_object() {
            "Приказ ФССП · Курган"
        } else {
            "Проверка адреса · fssp.gov.ru"
        })
        .with_inner_size(LogicalSize::new(1020., 730.));
    if value.is_object() {
        window = fit_order_window(window, owner);
    }
    if owner != 0 {
        window = window.with_owner_window(owner);
    }
    let window = window.build(&event_loop)?;
    let builder = WebViewBuilder::new();
    let builder = if value.is_object() {
        let selection = serde_json::to_vec(&value)?;
        builder
            .with_custom_protocol("osp".into(), move |_, req| {
                let (mime, body): (&str, Cow<'static, [u8]>) = match req.uri().path() {
                    "/" => (
                        "text/html; charset=utf-8",
                        Cow::Borrowed(include_bytes!("../assets/reader.html")),
                    ),
                    "/reader.js" => (
                        "text/javascript; charset=utf-8",
                        Cow::Borrowed(include_bytes!("../assets/reader.js")),
                    ),
                    "/pdf.min.mjs" => (
                        "text/javascript",
                        Cow::Owned(inflate(include_bytes!("../assets/pdf.min.mjs.gz"))),
                    ),
                    "/pdf.worker.min.mjs" => (
                        "text/javascript",
                        Cow::Owned(inflate(include_bytes!("../assets/pdf.worker.min.mjs.gz"))),
                    ),
                    "/order.pdf" => (
                        "application/pdf",
                        Cow::Borrowed(include_bytes!("../assets/order.pdf")),
                    ),
                    "/index.json" => (
                        "application/json",
                        Cow::Borrowed(include_bytes!("../assets/index.json")),
                    ),
                    "/selection" => ("application/json", Cow::Owned(selection.clone())),
                    _ => {
                        return Response::builder()
                            .status(404)
                            .body(Cow::Owned(Vec::new()))
                            .unwrap()
                    }
                };
                Response::builder()
                    .header("Content-Type", mime)
                    .header("Cache-Control", "no-store")
                    .body(body)
                    .unwrap()
            })
            .with_url("osp://localhost/")
    } else {
        let script = include_str!("../assets/form.js").replace(
            "__ADDRESS__",
            &format!(
                "Object.fromEntries(['region','city','street','home'].map((k,i)=>[k,{}[i]]))",
                value
            ),
        );
        builder
            .with_initialization_script(&script)
            .with_url("https://fssp.gov.ru/iss/osp")
    };
    let webview = builder.build(&window)?;
    event_loop.run(move |event, _, flow| {
        let _keep = (&window, &webview);
        *flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *flow = ControlFlow::Exit;
        }
    })
}
#[test]
fn targets() {
    let data: Value = serde_json::from_str(include_str!("../assets/index.json")).unwrap();
    let mut total = 0;
    for hits in data["targets"].as_object().unwrap().values() {
        for hit in hits.as_array().unwrap() {
            total += 1;
            assert!((1..=24).contains(&hit[0].as_u64().unwrap()));
            assert!(hit[1].as_f64().unwrap() + hit[2].as_f64().unwrap() <= 100.);
        }
    }
    assert_eq!(total, 762);
}
