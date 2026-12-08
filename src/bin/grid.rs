//! A small spreadsheet on the display shield: columns A-C, rows 1-7, a
//! formula bar for the selected cell, IronCalc doing the calculation.
//!
//! S1: select the next cell. S2: add 1 to the selected cell if it holds a
//! number (formulas recalculate).
//! Run with `cargo run --release --bin grid`.

#![no_std]
#![no_main]

extern crate alloc;

#[path = "../st7565.rs"]
mod st7565;

use alloc::{format, string::String, string::ToString};
use embedded_graphics::{
    image::{Image, ImageRaw},
    mono_font::{ascii::FONT_4X6, MonoTextStyle},
    pixelcolor::BinaryColor,
    prelude::*,
    primitives::{Line, PrimitiveStyle, Rectangle},
    text::{Baseline, Text},
};
use esp_backtrace as _;
use esp_hal::{
    delay::Delay,
    gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull},
    main,
    spi::{
        master::{Config, Spi},
        Mode,
    },
    time::{Instant, Rate},
};
use esp_println::println;
use ironcalc_base::Model;
use st7565::St7565;

esp_bootloader_esp_idf::esp_app_desc!();

const HEAP_SIZE: usize = 300 * 1024;

/// 120x21 px, 1 bit per pixel, made from IronCalc's assets/logo/png/black.png
const LOGO: &[u8] = include_bytes!("../../assets/ironcalc_logo_120x21.raw");
const LOGO_WIDTH: u32 = 120;

const COLS: i32 = 3;
const ROWS: i32 = 7;
const SHEET: [[&str; 3]; 7] = [
    ["Item", "Qty", "Cost"],
    ["Apples", "4", "=B2*0.35"],
    ["Bread", "1", "=B3*2.1"],
    ["Milk", "2", "=B4*0.99"],
    ["Eggs", "12", "=B5*0.25"],
    ["Total", "=SUM(B2:B5)", "=SUM(C2:C5)"],
    ["Max", "=MAX(B2:B5)", "=MAX(C2:C5)"],
];

// Layout in pixels. The 4x6 font: 4 px per character, 6 px per line.
const HEADER_W: i32 = 9; // row numbers
const COL_W: [i32; 3] = [40, 40, 39];
const BAR_H: i32 = 8; // formula bar, line at y = 7
const ROW_H: i32 = 7; // 6 px text + 1 px grid line
const CELL_CHARS: usize = 9;

fn uptime_ms() -> i64 {
    Instant::now().duration_since_epoch().as_millis() as i64
}

fn cell_name(row: i32, col: i32) -> String {
    format!("{}{}", (b'A' + col as u8) as char, row)
}

fn col_x(col: i32) -> i32 {
    HEADER_W + COL_W[..col as usize].iter().sum::<i32>()
}

fn build_model() -> Result<Model<'static>, String> {
    let mut model = Model::new_empty("grid", "en", "UTC", "en")?;
    model.set_max_evaluation_stack(16 * 1024);
    for (r, row) in SHEET.iter().enumerate() {
        for (c, input) in row.iter().enumerate() {
            model.set_user_input(0, r as i32 + 1, c as i32 + 1, input.to_string())?;
        }
    }
    model.evaluate();
    Ok(model)
}

fn draw_splash(lcd: &mut St7565, status: &str) {
    let text = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
    lcd.clear_buffer();
    let raw = ImageRaw::<BinaryColor>::new(LOGO, LOGO_WIDTH);
    Image::new(&raw, Point::new((128 - LOGO_WIDTH as i32) / 2, 14))
        .draw(lcd)
        .ok();
    let x = (128 - 4 * status.len() as i32) / 2;
    Text::with_baseline(status, Point::new(x, 46), text, Baseline::Top)
        .draw(lcd)
        .ok();
    lcd.flush();
}

fn draw_grid(lcd: &mut St7565, model: &Model, sel: (i32, i32)) -> Result<(), String> {
    let on = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
    let off = MonoTextStyle::new(&FONT_4X6, BinaryColor::Off);
    let line = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let fill = PrimitiveStyle::with_fill(BinaryColor::On);
    lcd.clear_buffer();

    // Formula bar: "B2 =B2*0.35"
    let (sr, sc) = sel;
    let mut bar = format!(
        "{} {}",
        cell_name(sr, sc),
        model.get_localized_cell_content(0, sr, sc + 1)?
    );
    if bar.len() > 32 {
        bar.truncate(31);
        bar.push('~');
    }
    Text::with_baseline(&bar, Point::new(1, 0), on, Baseline::Top)
        .draw(lcd)
        .ok();
    Line::new(Point::new(0, BAR_H - 1), Point::new(127, BAR_H - 1))
        .into_styled(line)
        .draw(lcd)
        .ok();

    // Column headers A B C, filled, letters inverted
    Rectangle::new(Point::new(0, BAR_H), Size::new(128, ROW_H as u32 - 1))
        .into_styled(fill)
        .draw(lcd)
        .ok();
    for col in 0..COLS {
        let x = col_x(col) + COL_W[col as usize] / 2 - 2;
        let letter = cell_name(0, col);
        Text::with_baseline(&letter[..1], Point::new(x, BAR_H), off, Baseline::Top)
            .draw(lcd)
            .ok();
    }

    for row in 1..=ROWS {
        let y = BAR_H + row * ROW_H; // top of the text
        // Row number, right-aligned in the header column
        let n = row.to_string();
        Text::with_baseline(
            &n,
            Point::new(HEADER_W - 1 - 4 * n.len() as i32, y),
            on,
            Baseline::Top,
        )
        .draw(lcd)
        .ok();
        // Grid line under the row
        Line::new(Point::new(0, y + 6), Point::new(127, y + 6))
            .into_styled(line)
            .draw(lcd)
            .ok();

        for col in 0..COLS {
            let x = col_x(col);
            let w = COL_W[col as usize];
            let selected = (row, col) == sel;
            if selected {
                Rectangle::new(Point::new(x + 1, y - 1), Size::new(w as u32 - 1, 7))
                    .into_styled(fill)
                    .draw(lcd)
                    .ok();
            }
            let mut value = model.get_formatted_cell_value(0, row, col + 1)?;
            let is_number = value.parse::<f64>().is_ok();
            if value.len() > CELL_CHARS {
                value.truncate(CELL_CHARS - 1);
                value.push('~');
            }
            let tx = if is_number {
                x + w - 1 - 4 * value.len() as i32 // right-aligned like a spreadsheet
            } else {
                x + 2
            };
            let style = if selected { off } else { on };
            Text::with_baseline(&value, Point::new(tx, y), style, Baseline::Top)
                .draw(lcd)
                .ok();
        }
    }

    // Vertical grid lines
    for col in 0..COLS {
        let x = col_x(col);
        Line::new(Point::new(x, BAR_H), Point::new(x, 63))
            .into_styled(line)
            .draw(lcd)
            .ok();
    }
    lcd.flush();
    Ok(())
}

#[main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    esp_alloc::heap_allocator!(size: HEAP_SIZE);
    ironcalc_base::platform::set_clock(uptime_ms);
    let delay = Delay::new();

    let spi = Spi::new(
        p.SPI2,
        Config::default()
            .with_frequency(Rate::from_mhz(1))
            .with_mode(Mode::_0),
    )
    .unwrap()
    .with_sck(p.GPIO6)
    .with_mosi(p.GPIO7);
    let out = OutputConfig::default();
    let mut lcd = St7565::new(
        spi,
        Output::new(p.GPIO18, Level::High, out),
        Output::new(p.GPIO19, Level::Low, out),
        Output::new(p.GPIO20, Level::High, out),
    );
    let pull_up = InputConfig::default().with_pull(Pull::Up);
    let s1 = Input::new(p.GPIO21, pull_up);
    let s2 = Input::new(p.GPIO22, pull_up);

    lcd.init();
    draw_splash(&mut lcd, "loading...");
    println!("IronCalc grid");

    let start = uptime_ms();
    let mut model = match build_model() {
        Ok(m) => m,
        Err(e) => {
            draw_splash(&mut lcd, "error, see serial");
            panic!("error: {}", e);
        }
    };
    let took = uptime_ms() - start;
    println!("model ready in {} ms, heap used {} bytes", took, esp_alloc::HEAP.used());
    draw_splash(&mut lcd, &format!("ready in {} ms", took));
    delay.delay_millis(1500);

    let mut sel = (2, 1); // B2
    if let Err(e) = draw_grid(&mut lcd, &model, sel) {
        println!("error: {}", e);
    }

    let (mut s1_was, mut s2_was) = (false, false);
    loop {
        let (s1_now, s2_now) = (s1.is_low(), s2.is_low());
        let mut changed = false;
        if s1_now && !s1_was {
            // next cell, row by row, wrapping around
            let index = ((sel.0 - 1) * COLS + sel.1 + 1) % (ROWS * COLS);
            sel = (index / COLS + 1, index % COLS);
            changed = true;
        }
        if s2_now && !s2_was {
            let (row, col) = sel;
            let content = model
                .get_localized_cell_content(0, row, col + 1)
                .unwrap_or_default();
            if let Ok(n) = content.parse::<f64>() {
                let start = uptime_ms();
                let new = (n + 1.0).to_string();
                if let Err(e) = model.set_user_input(0, row, col + 1, new.clone()) {
                    println!("error: {}", e);
                }
                model.evaluate();
                println!(
                    "{} = {}, evaluate {} ms",
                    cell_name(row, col),
                    new,
                    uptime_ms() - start
                );
                changed = true;
            }
        }
        if changed {
            if let Err(e) = draw_grid(&mut lcd, &model, sel) {
                println!("error: {}", e);
            }
        }
        s1_was = s1_now;
        s2_was = s2_now;
        delay.delay_millis(20); // debounce
    }
}
