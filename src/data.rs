use crate::Result;
use calamine::{Reader, Xlsx};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::LazyLock};

#[derive(Default, Serialize, Deserialize, Debug, Clone)]
pub struct Row {
    pub region: String,
    pub city: String,
    pub street: String,
    pub house: String,
    pub osp: String,
    pub details: Vec<String>,
    pub order: bool,
    #[serde(skip)]
    pub key: String,
    #[serde(skip)]
    pub(crate) city_end: usize,
    #[serde(skip)]
    pub service: String,
}
pub const LABELS: [&str; 7] = [
    "Адрес",
    "Старший судебный пристав",
    "Телефон",
    "Факс",
    "Часы приёма",
    "Справочная служба",
    "Районы обслуживания",
];
pub fn clean(s: &str) -> String {
    s.to_lowercase()
        .replace('ё', "е")
        .split(|c: char| !c.is_alphanumeric() && c != '/')
        .filter(|w| {
            !w.is_empty()
                && !matches!(
                    *w,
                    "г" | "город"
                        | "ул"
                        | "улица"
                        | "д"
                        | "дом"
                        | "с"
                        | "п"
                        | "деревня"
                        | "поселок"
                        | "село"
                )
        })
        .collect::<Vec<_>>()
        .join(" ")
}
fn missing(s: &str) -> bool {
    matches!(s.trim(), "" | "-" | "—" | "–" | "Не найдено" | "Не найден")
}
impl Row {
    pub fn columns(&self) -> [&str; 7] {
        let street = if self.street.is_empty() {
            "–"
        } else {
            &self.street
        };
        let house = if self.order || self.house.is_empty() {
            "–"
        } else {
            &self.house
        };
        let coverage = if self.order {
            self.house.as_str()
        } else if self.osp.is_empty() {
            "–"
        } else if !self.house.is_empty() {
            "Указанные дома"
        } else if self.street.is_empty() {
            "Весь населённый пункт"
        } else {
            "Вся улица"
        };
        [
            &self.region,
            &self.city,
            street,
            house,
            self.name(),
            coverage,
            self.source(),
        ]
    }
    pub fn init(&mut self) {
        self.key = clean(&self.city);
        self.city_end = self.key.len();
        if !self.street.is_empty() {
            if self.city_end > 0 {
                self.key.push(' ');
            }
            self.key.push_str(&clean(&self.street));
        }
        self.service = self.city.clone();
        if !self.street.is_empty() {
            self.service.push_str(", ");
            self.service.push_str(&self.street);
        }
        if !self.house.is_empty() {
            self.service.push_str(" · ");
            self.service.push_str(&self.house);
        } else if !self.osp.is_empty() {
            self.service.push_str(if self.street.is_empty() {
                " · Весь населённый пункт"
            } else {
                " · Вся улица"
            });
        }
    }
    pub fn source(&self) -> &'static str {
        if self.order {
            "Приказ по Кургану"
        } else {
            "Сайт ФССП"
        }
    }
    pub fn name(&self) -> &str {
        if self.osp.is_empty() {
            "ОСП не указан"
        } else {
            &self.osp
        }
    }
    pub fn info(&self) -> String {
        let mut s = format!(
            "{} · {}\n{}\n{}",
            self.name(),
            self.source(),
            self.region,
            self.service
        );
        for (label, v) in LABELS.iter().zip(&self.details) {
            if !v.is_empty() {
                s.push_str(&format!("\n{label} — {v}"));
            }
        }
        s
    }
}
pub fn read(path: &Path) -> Result<Vec<Row>> {
    let mut book: Xlsx<_> = calamine::open_workbook(path)?;
    let mut rows = vec![];
    for sheet in book.sheet_names() {
        let range = book.worksheet_range(&sheet)?;
        let mut it = range.rows();
        let Some(head) = it.next() else { continue };
        let headers: Vec<_> = head
            .iter()
            .map(|x| x.to_string().trim().to_lowercase().replace('ё', "е"))
            .collect();
        let order = sheet == "Курган по приказу ФССП";
        let schema = if order {
            vec!["населенный пункт", "улица", "осп", "обслуживание"]
        } else {
            vec![
                "субъект рф",
                "населенный пункт",
                "улица",
                "дом",
                "осп",
                "на каком уровне определен осп",
                "адрес",
                "фио старшего судебного пристава",
                "телефон",
                "факс",
                "часы приема",
                "телефона справочной службы",
                "районы обслуживания",
            ]
        };
        if !order && !headers.iter().any(|h| h == "субъект рф") {
            continue;
        }
        let indices = schema
            .iter()
            .map(|s| {
                headers
                    .iter()
                    .position(|h| h == s)
                    .ok_or_else(|| format!("Лист «{sheet}» — нет столбца «{s}»"))
            })
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for (i, cells) in it.enumerate() {
            let get = |j: usize| {
                let v = cells
                    .get(indices[j])
                    .map(|x| x.to_string())
                    .unwrap_or_default();
                if missing(&v) {
                    String::new()
                } else {
                    v.trim().to_owned()
                }
            };
            if cells.iter().all(|c| c.to_string().trim().is_empty()) {
                continue;
            }
            let mut row = if order {
                Row {
                    region: "Курганская область".into(),
                    city: get(0),
                    street: get(1),
                    osp: get(2),
                    house: get(3),
                    order,
                    ..Default::default()
                }
            } else {
                Row {
                    region: get(0),
                    city: get(1),
                    street: get(2),
                    house: get(3),
                    osp: get(4),
                    details: (6..13).map(get).collect(),
                    ..Default::default()
                }
            };
            if row.city.is_empty() || row.region.is_empty() {
                return Err(format!(
                    "Лист «{sheet}», строка {} — нет региона или населённого пункта",
                    i + 2
                )
                .into());
            }
            row.init();
            rows.push(row);
        }
    }
    if rows.is_empty() {
        return Err("В книге нет строк справочника".into());
    }
    Ok(rows)
}
static RANGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d+[а-яa-z/\d]*)\s*(?:[-–—]|по)\s*(\d+[а-яa-z/\d]*)").unwrap());
static NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:стр|к)?\d+[а-яa-z/\d]*").unwrap());
fn matches_house(text: &str, number: &str) -> bool {
    let text = text
        .to_lowercase()
        .replace('ё', "е")
        .replace("стр. ", "стр")
        .replace("стр ", "стр");
    if text.is_empty() || text.contains("вся улица") || text.contains("вся территория")
    {
        return true;
    }
    let n = number.parse::<u32>().ok();
    for part in text.split([',', ';', '\n']) {
        let odd = part.contains("нечет");
        let even = !odd && part.contains("четн");
        if let Some(n) = n {
            if (odd && n % 2 == 0) || (even && n % 2 == 1) {
                continue;
            }
            if let Some(c) = RANGE.captures(part) {
                if let (Ok(a), Ok(b)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) {
                    if n >= a && n <= b && (odd || even || a % 2 != b % 2 || a % 2 == n % 2) {
                        return true;
                    }
                    continue;
                }
            }
            if odd || even {
                if let Some(x) = NUM.find(part).and_then(|x| x.as_str().parse::<u32>().ok()) {
                    if part.contains("до ") {
                        if n <= x {
                            return true;
                        }
                    } else if n >= x {
                        return true;
                    }
                } else {
                    return true;
                }
                continue;
            }
        }
        if NUM.find_iter(part).any(|x| x.as_str() == number) {
            return true;
        }
    }
    false
}
fn rank(row: &Row, phrase: &str, words: &[&str]) -> usize {
    let (city, street) = row.key.split_at(row.city_end);
    let street = street.trim_start();
    let name = [
        "пр кт ",
        "проспект ",
        "пер ",
        "переулок ",
        "пл ",
        "площадь ",
        "б р ",
        "шоссе ",
        "проезд ",
    ]
    .iter()
    .find_map(|prefix| street.strip_prefix(prefix))
    .unwrap_or(street);
    if phrase.is_empty()
        || phrase == city
        || phrase == street
        || phrase == name
        || phrase == row.key
    {
        return 0;
    }
    let mut worst = 1;
    for word in words {
        let mut best = 3;
        for token in row.key.split([' ', '/']) {
            if token == *word {
                best = 1;
                break;
            }
            if token.starts_with(word) {
                best = 2;
            }
        }
        worst = worst.max(best);
    }
    worst
}

pub fn search(rows: &[Row], region: &str, q: &str) -> Vec<usize> {
    let query = clean(q);
    let mut words: Vec<_> = query.split_whitespace().collect();
    let number = if words.len() > 1
        && words
            .last()
            .is_some_and(|s| NUM.find(s).is_some_and(|x| x.as_str() == *s))
    {
        words.pop()
    } else {
        None
    };
    let phrase = words.join(" ");
    let mut groups: [Vec<usize>; 16] = Default::default();
    for (i, r) in rows.iter().enumerate() {
        if !region.is_empty() && r.region != region {
            continue;
        }
        if words.iter().all(|s| r.key.contains(s))
            && number.is_none_or(|n| {
                r.key.split_whitespace().any(|x| x == n) || matches_house(&r.house, n)
            })
        {
            let group = 8 * usize::from(r.osp.is_empty())
                + 2 * rank(r, &phrase, &words)
                + usize::from(!r.order);
            groups[group].push(i);
        }
    }
    groups.into_iter().flatten().collect()
}
#[test]
fn ranges() {
    assert!(matches_house("нечётные 1–21, чётные 2–22", "22"));
    assert!(!matches_house("1-91", "40"));
    assert!(!matches_house("ДОМ 11, 12", "1"));
    assert!(matches_house("ДОМ стр2,стр4", "стр4"));
    assert!(matches_house("чётные с 56, нечётные с 43", "45"));
    assert!(!matches_house("чётные с 56, нечётные с 43", "44"));
}
#[test]
fn relevance() {
    let make = |city: &str, street: &str, order| {
        let mut row = Row {
            city: city.into(),
            street: street.into(),
            order,
            ..Default::default()
        };
        row.init();
        row
    };
    let mut known = make("Тюмень", "Сургутская", false);
    known.osp = "ОСП".into();
    assert_eq!(
        search(&[make("Сургут", "", false), known], "", "Сургут"),
        [1, 0]
    );
    let rows = [
        make("г Тюмень", "ул Сургутская", false),
        make("г Сургут", "", false),
        make("г Курган", "ул Серёжи Тюленина", true),
        make("г Курган", "ул Ленина", false),
        make("г Курган", "ул. Ленина", true),
        make("г Тюмень", "пл имени Ленина", false),
        make("г Тюмень", "ул Ленинара", false),
    ];
    assert_eq!(search(&rows, "", "Сургут"), [1, 0]);
    assert_eq!(search(&rows, "", "Ленина"), [4, 3, 5, 6, 2]);
    assert_eq!(search(&rows, "", "Курган Ленина"), [4, 3, 2]);
    assert_eq!(search(&rows, "", ""), [2, 4, 0, 1, 3, 5, 6]);
}
#[test]
fn lookup() {
    let mut r = Row {
        city: "г. Курган".into(),
        street: "ул. Зелёная".into(),
        house: "1–21".into(),
        region: "Курганская область".into(),
        ..Default::default()
    };
    r.init();
    let rows = [r];
    assert_eq!(search(&rows, "", "кург зелен 3"), [0]);
    assert!(search(&rows, "", "кург зелен 2").is_empty());
    assert!(search(&rows, "Другой", "").is_empty());
    assert!(search(&rows, "", "Полевая").is_empty());
    assert_eq!(rows[0].name(), "ОСП не указан");
}
