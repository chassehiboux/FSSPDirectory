#![windows_subsystem = "windows"]
mod data;
mod proof;
mod sync;
use cpui::{App, Bitmap, FileDialog, IconName, Options, Ui};
use data::Row;
use std::{
    sync::mpsc::{channel, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
enum Event {
    Loaded(u64, Vec<Row>),
    Preview(Vec<Row>),
    Progress(String, f64),
    Done(String),
    Auth(bool),
    Available(serde_json::Value),
}
use cpui::Appearance;
fn table_line(ui: &mut Ui<'_>, cells: [&str; 7], widths: [f32; 7], header: bool) {
    let dark = ui.theme().is_dark();
    for (i, label) in cells.iter().enumerate() {
        let cell = ui
            .text(label)
            .text_sm()
            .w(widths[i])
            .line_clamp(if header { 2 } else { 4 });
        if !header && i == 6 {
            let color = match (*label == "Приказ по Кургану", dark) {
                (true, true) => 0x6ee7a4,
                (true, false) => 0x08733e,
                (false, true) => 0x80baff,
                (false, false) => 0x1457bb,
            };
            cell.text_color(cpui::Color::hex(color)).font_semibold();
        } else if header || i == 4 {
            cell.font_semibold();
        }
    }
}

struct Directory {
    rows: Vec<Row>,
    results: Vec<usize>,
    regions: Vec<(String, String)>,
    region: String,
    query: String,
    selected: Option<usize>,
    id: u64,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    busy: bool,
    admin: bool,
    status: String,
    progress: Option<f64>,
    pending: Option<Vec<Row>>,
    upgrade: Option<serde_json::Value>,
    last: Instant,
}
fn regions(rows: &[Row]) -> Vec<(String, String)> {
    let set = rows
        .iter()
        .map(|r| &r.region)
        .collect::<std::collections::BTreeSet<_>>();
    std::iter::once((String::new(), "Все регионы".into()))
        .chain(set.into_iter().map(|s| (s.clone(), s.clone())))
        .collect()
}
impl Directory {
    fn start() -> Self {
        let (tx, rx) = channel();
        let mut d = Self {
            rows: vec![],
            results: vec![],
            regions: regions(&[]),
            region: String::new(),
            query: String::new(),
            selected: None,
            id: 0,
            tx,
            rx,
            busy: false,
            admin: false,
            status: String::new(),
            progress: None,
            pending: None,
            upgrade: None,
            last: Instant::now(),
        };
        d.refresh();
        d
    }
    fn job(
        &mut self,
        label: &str,
        f: impl FnOnce(Sender<Event>) -> Result<String> + Send + 'static,
    ) {
        self.busy = true;
        self.status = label.into();
        self.progress = None;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let message = f(tx.clone()).unwrap_or_else(|e| format!("Ошибка — {e}"));
            let _ = tx.send(Event::Done(message));
        });
    }
    fn upgrade_now(&mut self) {
        if let Some(release) = self.upgrade.clone() {
            self.job("Обновляем приложение…", move |tx| {
                sync::install(release, |p| {
                    tx.send(Event::Progress("Обновляем приложение…".into(), p))
                        .ok();
                })?;
                Ok(String::new())
            });
        }
    }
    fn refresh(&mut self) {
        self.last = Instant::now();
        let auth = self.tx.clone();
        thread::spawn(move || {
            let _ = auth.send(Event::Auth(sync::admin()));
        });
        let mut id = self.id;
        self.job("Проверяем обновления…", move |tx| {
            if id == 0 {
                if let Some((num, rows)) = sync::cached() {
                    id = num;
                    tx.send(Event::Loaded(id, rows)).ok();
                }
            }
            Ok(sync::update(
                id,
                |s, p| {
                    tx.send(Event::Progress(s.into(), p)).ok();
                },
                |n, r| {
                    tx.send(Event::Loaded(n, r)).ok();
                },
                |r| {
                    tx.send(Event::Available(r)).ok();
                },
            )
            .unwrap_or_else(|e| format!("Не удалось проверить обновления — {e}")))
        });
    }
    fn filter(&mut self) {
        self.selected = None;
        self.results = data::search(&self.rows, &self.region, &self.query);
    }
}
impl App for Directory {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Loaded(id, rows) => {
                    self.id = id;
                    self.rows = rows;
                    self.regions = regions(&self.rows);
                    if !self.regions.iter().any(|(s, _)| s == &self.region) {
                        self.region.clear()
                    }
                    self.filter();
                }
                Event::Progress(s, p) => {
                    self.status = s;
                    self.progress = Some(p);
                }
                Event::Preview(rows) => self.pending = Some(rows),
                Event::Available(r) => {
                    if self.upgrade.as_ref().map(|old| &old["tag_name"]) != Some(&r["tag_name"]) {
                        self.upgrade = Some(r);
                        ui.open_dialog("upgrade");
                    }
                }
                Event::Auth(b) => self.admin = b,
                Event::Done(s) => {
                    self.busy = false;
                    self.progress = None;
                    self.status = s;
                }
            }
        }
        if !self.busy && self.pending.is_none() && self.last.elapsed() > Duration::from_secs(3600) {
            self.refresh()
        }
        if let Some(path) = ui
            .file_dialog_result("import")
            .and_then(|a| a.first())
            .cloned()
        {
            if self.admin && !self.busy && self.pending.is_none() {
                self.job("Проверяем книгу Excel…", move |tx| {
                    let rows = data::read(&path)?;
                    tx.send(Event::Preview(rows)).ok();
                    Ok("Проверьте данные перед публикацией".into())
                });
            }
        }
        ui.request_repaint_after(Duration::from_millis(if self.busy { 120 } else { 1500 }));
        ui.dialog("upgrade")
            .title("Доступно обновление")
            .children(|ui| {
                if let Some(r) = &self.upgrade {
                    ui.text(r["name"].as_str().unwrap_or("Новая версия справочника"))
                        .font_semibold();
                    ui.scroll().w_fill().h(160).children(|ui| {
                        ui.text(
                            r["body"]
                                .as_str()
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or("Описание изменений отсутствует"),
                        )
                        .w_fill();
                    });
                    ui.row().gap(8).children(|ui| {
                        if ui.button("Обновить и перезагрузить").primary().clicked()
                        {
                            ui.close_dialog("upgrade");
                            self.upgrade_now();
                        }
                        if ui.button("Пропустить").clicked() {
                            ui.close_dialog("upgrade");
                        }
                    });
                }
            });
        let t = ui.theme();
        let stripe = t.background.mix(t.foreground, 0.035);
        let tint = t.background.mix(t.accent, 0.12);
        ui.column().fill().p(20).gap(12).children(|ui|{
 ui.row().w_fill().items_center().gap(10).children(|ui|{
 ui.heading("Справочник ОСП");ui.text(&self.status).muted().text_sm().line_clamp(2).w_fill();
 if let Some(p)=self.progress{ui.progress(p).w(120);}
 let mut dark=t.is_dark();
 ui.segmented(&mut dark).aria_label("Тема").children(|group|{
     group.item(false,"Светлая");
     group.item(true,"Тёмная");
 });
 if dark!=t.is_dark(){
     ui.set_appearance(if dark {Appearance::Dark}else{Appearance::Light});
 }
 if !self.busy&&self.pending.is_none(){
 if self.upgrade.is_some(){
     if ui.button("Перезапустить для обновления").primary().clicked(){self.upgrade_now()}
 }else if ui.button("Обновить").clicked(){self.refresh()}
 if self.admin&&ui.button("Импорт Excel").primary().clicked(){ui.show_file_dialog("import",FileDialog::open_file().filter("Книга Excel",&["xlsx"]));}
 }
 });
 if let Some(rows)=&self.pending{
 let n=rows.len();let count=regions(rows).len()-1;let order=rows.iter().filter(|r|r.order).count();let missing=rows.iter().filter(|r|r.osp.is_empty()).count();
 ui.column().w_fill().p(16).gap(8).bg(tint).children(|ui|{
 ui.text(format!("Регионов — {count}     Записей — {n}     Без ОСП — {missing}     По приказу — {order}")).font_semibold();
 ui.text(format!("Сейчас записей — {}. После публикации адреса и контакты отделов будут общедоступны на GitHub.",self.rows.len()));
 ui.row().gap(8).children(|ui|{
 if ui.button("Опубликовать на GitHub").primary().clicked(){
 let rows=self.pending.take().unwrap();self.job("Публикуем справочник…",move|tx|{let id=sync::publish(&rows)?;tx.send(Event::Loaded(id,rows)).ok();Ok("Справочник опубликован".into())});}
 if ui.button("Отмена").clicked(){self.pending=None;self.status="Публикация отменена".into()}
 });
 });
 }
 let old=(self.query.clone(),self.region.clone());
 ui.row().w_fill().items_center().gap(10).children(|ui|{
 ui.text_input(&mut self.query).placeholder("Населённый пункт, улица или адрес с номером дома").icon(IconName::Search).clearable().w_fill();
 ui.select(&mut self.region,&self.regions).w(255);
 });
 if old.0!=self.query||old.1!=self.region{self.filter()}
 let available=ui.available_width()-228.;
 let widths=[0.14,0.145,0.14,0.10,0.21,0.155,0.11].map(|f:f32|(available*f).floor());
 ui.row().w_fill().items_center().gap(12).px(14).py(10).bg(tint).children(|ui|{
 table_line(ui,["Субъект РФ","Населённый пункт","Улица","Дом","ОСП","Обслуживание","Источник"],widths,true);
 ui.text("Проверка").font_semibold().text_sm().w(102);
 });
 if self.results.is_empty(){
 ui.column().fill().items_center().justify_center().gap(10).children(|ui|{
 if self.id!=0{ui.heading("Информация по запросу не найдена");ui.text("Проверьте написание адреса или смените регион").muted();}
 else if self.busy{ui.heading("Загружаем справочник…");}
 else{ui.heading("Нет локального справочника");ui.text(if self.admin{"Для первой публикации нажмите «Импорт Excel» и выберите книгу справочника."}else{"После публикации данные загрузятся автоматически."}).muted();}
 });
 }else{
 ui.list(self.results.len()).row_height(78).fill().show(|ui,i|{
 let index=self.results[i];let row=&self.rows[index];
 let bg=if self.selected==Some(index){tint}else if i%2==1{stripe}else{t.background};
 let (check,resp)=ui.row().fill().items_center().px(14).gap(12).bg(bg).hover(|s|s.bg(tint)).children_with_response(|ui|{
 table_line(ui,row.columns(),widths,false);
 ui.button("Проверить").w(102).clicked()
 });
 if check{if let Err(e)=proof::open(&self.rows,index){self.status=e.to_string()}}else if resp.clicked(){self.selected=if self.selected==Some(index){None}else{Some(index)}}
 });
 }
 if let Some(index)=self.selected{
 let row=&self.rows[index];let info=row.info();
 ui.column().w_fill().p(12).bg(stripe).gap(6).children(|ui|{
 ui.row().w_fill().gap(8).items_center().children(|ui|{
 ui.text(if row.osp.is_empty(){"Адрес есть в справочнике ФССП, отдел не указан"}else{row.name()}).font_semibold().w_fill();
 if ui.button("Копировать").clicked(){ui.copy_text(&info);}
 if ui.button("Закрыть").clicked(){self.selected=None;}
 });
 ui.scroll().w_fill().h(130).children(|ui|{ui.text(info.split_once('\n').unwrap().1).w_fill();});
 });
 }
 ui.row().w_fill().gap(10).children(|ui|{
 ui.text(format!("Найдено {} из {}",self.results.len(),self.rows.len())).font_semibold().text_sm();
 ui.text("Нажмите на строку, чтобы увидеть подробности").muted().text_sm().w_fill();
 ui.text(concat!("v",env!("CARGO_PKG_VERSION"))).muted().text_sm();
 });
 });
    }
}
fn main() {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next();
    if mode.as_ref().is_some_and(|s| s == "--proof") {
        let owner = args
            .next()
            .and_then(|v| v.to_str()?.parse().ok())
            .unwrap_or_default();
        if let Err(e) = proof::run(owner) {
            proof::error(&format!(
                "Не удалось открыть источник. Проверьте наличие Microsoft Edge WebView2. {e}"
            ))
        }
        return;
    }
    if mode.is_some_and(|s| s == "--check") {
        if let (Some(p), Some(out)) = (args.next(), args.next()) {
            let report = data::read(std::path::Path::new(&p))
                .map(|rows| {
                    format!(
                        "{} rows, {} regions, {} order, {} no OSP",
                        rows.len(),
                        regions(&rows).len() - 1,
                        rows.iter().filter(|r| r.order).count(),
                        rows.iter().filter(|r| r.osp.is_empty()).count()
                    )
                })
                .unwrap_or_else(|e| e.to_string());
            if let Ok(mut f) = std::fs::File::create_new(out) {
                use std::io::Write;
                let _ = f.write_all(report.as_bytes());
            }
        }
        return;
    }
    let icon = Bitmap::from_rgba(48, 48, include_bytes!("../app.rgba").to_vec()).unwrap();
    let _ = cpui::run(
        Options::new("Справочник ОСП")
            .appearance(Appearance::System)
            .size(1340, 740)
            .min_size(860, 540)
            .icon(icon),
        Directory::start(),
    );
}
