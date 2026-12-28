use serde::{Deserialize, Serialize};

use crate::{ItemKind, Page};

pub const PAGE_LEFT: f64 = 20.0;
pub const PAGE_TOP: f64 = 44.0;
pub const PAGE_WIDTH: f64 = 440.0;
pub const PAGE_HEIGHT: f64 = 200.0;

const LINE_HEIGHT: f64 = 18.0;
const LABEL_SPACE: f64 = 4.0;
const ROW: f64 = 24.0;
const GAP: f64 = 2.0;
const CELL: f64 = 40.0;
const TABLE_HEAD: f64 = 20.0;
const TABLE_ROW: f64 = 22.0;
const CARD: f64 = 88.0;
const CARD_HEIGHT: f64 = 68.0;
const COLUMN_GAP: f64 = 8.0;
const SEEK_TIMES: f64 = 52.0;
const ICON_GAP: f64 = 8.0;
const SEGMENTS: usize = 40;
const STRIDE: i32 = 4096;
const TEXT_LINE: i32 = 4095;
const HEAD_LINE: i32 = 4094;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RectPart {
    Item,
    Label,
    Heading,
    Gap,
    Picture,
    Canvas,
    Seek,
    SeekSegment(usize),
    Icon(usize),
    TableTitle,
    TableHead,
    TableRow(usize),
    CarsTitle,
    Car(usize),
}

/// One layout/hit rectangle from the game's page model, in screen dots before scrolling.
/// The editor clips this content to PAGE_WIDTH x PAGE_HEIGHT at PAGE_LEFT/PAGE_TOP and scrolls it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct LayoutRect {
    pub item: usize,
    pub part: RectPart,
    /// The game's line number: item index * 4096, plus a row, car, icon or seek segment.
    pub line: i32,
    pub focusable: bool,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug)]
struct Line {
    number: i32,
    item: usize,
    part: Option<RectPart>,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    focusable: bool,
}

pub fn layout(page: &Page) -> Vec<LayoutRect> {
    lines(page)
        .into_iter()
        .filter_map(|line| {
            let part = line.part?;
            if part == RectPart::Gap {
                return None;
            }
            Some(LayoutRect {
                item: line.item,
                part,
                line: line.number,
                focusable: line.focusable,
                x: PAGE_LEFT + line.x,
                y: PAGE_TOP + line.y,
                width: line.w,
                height: line.h,
            })
        })
        .collect()
}

fn lines(page: &Page) -> Vec<Line> {
    let mut out = Vec::new();
    let mut y: f64 = 0.0;
    let mut row: f64 = 0.0;
    let mut column = 0i32;
    let columns = page.columns.unwrap_or(1).clamp(1, 3);
    let cell = (PAGE_WIDTH - COLUMN_GAP * f64::from(columns - 1)) / f64::from(columns);

    for (index, item) in page.items.iter().enumerate() {
        if item.hidden {
            continue;
        }
        let number = (index as i32).saturating_mul(STRIDE);
        let live = !item.disabled;
        match item.kind {
            ItemKind::Button | ItemKind::Toggle | ItemKind::Choice | ItemKind::Slider | ItemKind::Input | ItemKind::Progress => {
                let h = if columns == 1 || item.kind == ItemKind::Button { ROW } else { CELL };
                out.push(Line {
                    number,
                    item: index,
                    part: Some(RectPart::Item),
                    x: f64::from(column) * (cell + COLUMN_GAP),
                    y,
                    w: cell,
                    h,
                    focusable: live && item.kind != ItemKind::Progress,
                });
                row = row.max(h);
                column += 1;
                if column == columns {
                    end_row(&mut y, &mut row, &mut column);
                }
            }
            ItemKind::Label => {
                let count = wrapped_count(item.text.as_deref().unwrap_or(""), PAGE_WIDTH - 8.0);
                whole(&mut out, &mut y, &mut row, &mut column, index, number, PAGE_WIDTH, count as f64 * LINE_HEIGHT + LABEL_SPACE, false, RectPart::Label);
            }
            ItemKind::Heading => whole(&mut out, &mut y, &mut row, &mut column, index, number, PAGE_WIDTH, ROW, false, RectPart::Heading),
            ItemKind::Gap => whole(&mut out, &mut y, &mut row, &mut column, index, number, PAGE_WIDTH, 10.0, false, RectPart::Gap),
            ItemKind::Picture => whole(
                &mut out,
                &mut y,
                &mut row,
                &mut column,
                index,
                number,
                f64::from(item.width.unwrap_or(200)).clamp(1.0, PAGE_WIDTH),
                f64::from(item.height.unwrap_or(100)),
                false,
                RectPart::Picture,
            ),
            ItemKind::Canvas => whole(
                &mut out,
                &mut y,
                &mut row,
                &mut column,
                index,
                number,
                PAGE_WIDTH,
                f64::from(item.height.unwrap_or(100)),
                false,
                RectPart::Canvas,
            ),
            ItemKind::Seek => {
                end_row(&mut y, &mut row, &mut column);
                out.push(Line { number: number + TEXT_LINE, item: index, part: Some(RectPart::Seek), x: 0.0, y, w: PAGE_WIDTH, h: ROW, focusable: false });
                let wide = (PAGE_WIDTH - 2.0 * SEEK_TIMES) / SEGMENTS as f64;
                for segment in 0..SEGMENTS {
                    out.push(Line {
                        number: number + segment as i32,
                        item: index,
                        part: Some(RectPart::SeekSegment(segment)),
                        x: SEEK_TIMES + wide * segment as f64,
                        y,
                        w: wide,
                        h: ROW,
                        focusable: live,
                    });
                }
                y += ROW + GAP;
            }
            ItemKind::Icons => {
                end_row(&mut y, &mut row, &mut column);
                let buttons = item.buttons.as_deref().unwrap_or(&[]);
                let w = if item.large { 64.0 } else { 44.0 };
                let h = if item.large { 40.0 } else { 28.0 };
                let n = buttons.len() as f64;
                let mut x = ((PAGE_WIDTH - n * w - (n - 1.0) * ICON_GAP) / 2.0).floor();
                for (button, _) in buttons.iter().enumerate() {
                    out.push(Line {
                        number: number + button as i32,
                        item: index,
                        part: Some(RectPart::Icon(button)),
                        x,
                        y,
                        w,
                        h,
                        focusable: live,
                    });
                    x += w + ICON_GAP;
                }
                y += h + 2.0 * GAP;
            }
            ItemKind::Table => {
                end_row(&mut y, &mut row, &mut column);
                if item.text.as_deref().is_some_and(|text| !text.is_empty()) {
                    out.push(Line { number: number + TEXT_LINE, item: index, part: Some(RectPart::TableTitle), x: 0.0, y, w: PAGE_WIDTH, h: ROW, focusable: false });
                    y += ROW;
                }
                if item.head.as_ref().is_some_and(|head| !head.is_empty()) {
                    out.push(Line { number: number + HEAD_LINE, item: index, part: Some(RectPart::TableHead), x: 0.0, y, w: PAGE_WIDTH, h: TABLE_HEAD, focusable: false });
                    y += TABLE_HEAD;
                }
                let pressable = item.action.is_some();
                for (row_index, _) in item.rows.as_deref().unwrap_or(&[]).iter().enumerate() {
                    out.push(Line {
                        number: number + row_index as i32,
                        item: index,
                        part: Some(RectPart::TableRow(row_index)),
                        x: 0.0,
                        y,
                        w: PAGE_WIDTH,
                        h: TABLE_ROW,
                        focusable: live && pressable,
                    });
                    y += TABLE_ROW;
                }
                y += GAP;
            }
            ItemKind::Cars => {
                end_row(&mut y, &mut row, &mut column);
                if item.text.as_deref().is_some_and(|text| !text.is_empty()) {
                    out.push(Line { number: number + TEXT_LINE, item: index, part: Some(RectPart::CarsTitle), x: 0.0, y, w: PAGE_WIDTH, h: ROW, focusable: false });
                    y += ROW;
                }
                let cars = item.cars.as_deref().unwrap_or(&[]);
                for (car, _) in cars.iter().enumerate() {
                    out.push(Line {
                        number: number + car as i32,
                        item: index,
                        part: Some(RectPart::Car(car)),
                        x: (car % 5) as f64 * CARD,
                        y: y + (car / 5) as f64 * CARD_HEIGHT,
                        w: CARD,
                        h: CARD_HEIGHT,
                        focusable: live,
                    });
                }
                y += cars.len().div_ceil(5) as f64 * CARD_HEIGHT + GAP;
            }
        }
    }
    end_row(&mut y, &mut row, &mut column);
    out
}

fn end_row(y: &mut f64, row: &mut f64, column: &mut i32) {
    if *column > 0 {
        *y += *row + GAP;
    }
    *column = 0;
    *row = 0.0;
}

#[allow(clippy::too_many_arguments)]
fn whole(
    out: &mut Vec<Line>,
    y: &mut f64,
    row: &mut f64,
    column: &mut i32,
    item: usize,
    number: i32,
    width: f64,
    height: f64,
    focusable: bool,
    part: RectPart,
) {
    end_row(y, row, column);
    out.push(Line { number, item, part: Some(part), x: 0.0, y: *y, w: width, h: height, focusable });
    *y += height + GAP;
}

fn wrapped_count(text: &str, width: f64) -> usize {
    let space = width_of(" ");
    let mut lines = 1usize;
    let mut used = 0.0;
    let mut empty = true;
    let mut word = String::new();
    for c in text.chars().chain(std::iter::once('\n')) {
        if c != ' ' && c != '\n' {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            let w = width_of(&word);
            if !empty && used + space + w > width {
                lines += 1;
                used = 0.0;
                empty = true;
            }
            if !empty {
                used += space;
            }
            used += w;
            empty = false;
            word.clear();
        }
        if c == '\n' {
            lines += 1;
            used = 0.0;
            empty = true;
        }
    }
    lines - 1
}

fn width_of(text: &str) -> f64 {
    let bytes = text.as_bytes();
    let mut tenths = 0i32;
    for (i, c) in bytes.iter().copied().enumerate() {
        if (0x20..0x7f).contains(&c) {
            tenths += i32::from(LATIN[(c - 0x20) as usize]);
        } else if (c == 0xc2 || c == 0xc3) && i + 1 < bytes.len() {
            let index = (i32::from(c & 3) * 64 + i32::from(bytes[i + 1] & 0x3f) - 0xa0).clamp(0, 0x5f);
            tenths += i32::from(LATIN1[index as usize]);
        } else if c & 0xc0 == 0xc0 {
            tenths += 98;
        }
    }
    tenths as f64 / 10.0
}

const LATIN: &[u8] = &[
    49, 38, 51, 86, 98, 117, 107, 36, 51, 51, 62, 83, 39, 59, 39, 61, 101, 101, 101, 101, 101, 101, 101, 101, 101,
    101, 43, 43, 78, 88, 78, 99, 111, 104, 99, 106, 106, 94, 93, 107, 107, 42, 94, 97, 92, 121, 106, 109, 101, 108,
    102, 99, 98, 107, 103, 126, 102, 101, 95, 52, 55, 52, 68, 66, 44, 86, 90, 87, 90, 88, 60, 89, 89, 41, 49, 82,
    41, 121, 88, 89, 90, 90, 67, 82, 65, 89, 84, 110, 83, 82, 78, 44, 37, 44, 68,
];

const LATIN1: &[u8] = &[
    49, 38, 87, 101, 75, 98, 49, 81, 66, 108, 51, 82, 73, 84, 108, 66, 51, 84, 60, 60, 66, 88, 80, 53, 66, 60, 51,
    82, 111, 111, 111, 99, 104, 104, 104, 104, 104, 104, 121, 106, 94, 94, 94, 94, 43, 43, 43, 43, 106, 106, 109,
    109, 109, 109, 109, 84, 109, 107, 107, 107, 107, 101, 99, 89, 86, 86, 86, 86, 86, 86, 121, 87, 88, 88, 88, 88,
    41, 41, 41, 41, 89, 88, 89, 89, 89, 89, 89, 85, 89, 89, 89, 89, 89, 82, 90, 82,
];
