#![no_std]
#![no_main]

extern crate alloc;

mod st7565;

use alloc::{
    format,
    string::{String, ToString},
};
use embedded_graphics::{
    mono_font::{ascii::FONT_4X6, MonoTextStyle},
    pixelcolor::BinaryColor,
    prelude::*,
    primitives::{PrimitiveStyle, Rectangle},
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

const INPUTS: [&str; 8] = [
    "21",
    "=A1*2",
    "=SUM(A1:A2)+SQRT(16)",
    "=CONCATENATE(\"Hello from \", \"IronCalc\")",
    "=SIN(PI()/6)",
    "=NORM.DIST(1,0,1,TRUE)",
    "=TEXT(1234.5,\"#,##0.00\")",
    "=IF(ISNUMBER(SEARCH(\"calc\",A4)),\"found\",\"no\")",
];

/// Characters per line with the 4x6 font on a 128 px wide screen.
const LINE_CHARS: usize = 32;

fn uptime_ms() -> i64 {
    Instant::now().duration_since_epoch().as_millis() as i64
}

fn build_model() -> Result<Model<'static>, String> {
    println!("heap: {} bytes free of {}", esp_alloc::HEAP.free(), HEAP_SIZE);
    let start = uptime_ms();
    let mut model = Model::new_empty("esp32", "en", "UTC", "en")?;
    // The stack is what is left of the RAM: unwind long before it runs out
    model.set_max_evaluation_stack(16 * 1024);
    println!(
        "new_empty: {} ms, heap used {} bytes",
        uptime_ms() - start,
        esp_alloc::HEAP.used()
    );
    for (i, input) in INPUTS.iter().enumerate() {
        model.set_user_input(0, i as i32 + 1, 1, input.to_string())?;
    }
    let start = uptime_ms();
    model.evaluate();
    println!("evaluate: {} ms", uptime_ms() - start);
    Ok(model)
}

fn print_sheet(model: &Model) -> Result<(), String> {
    for row in 1..=INPUTS.len() as i32 {
        println!(
            "A{}: {}  ->  {}",
            row,
            model.get_localized_cell_content(0, row, 1)?,
            model.get_formatted_cell_value(0, row, 1)?
        );
    }
    Ok(())
}

/// Title bar, one line per cell, and a help line at the bottom.
fn draw_sheet(lcd: &mut St7565, model: &Model, show_formulas: bool) -> Result<(), String> {
    let text = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
    let inverted = MonoTextStyle::new(&FONT_4X6, BinaryColor::Off);
    lcd.clear_buffer();

    Rectangle::new(Point::zero(), Size::new(128, 7))
        .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
        .draw(lcd)
        .ok();
    let title = if show_formulas { "IronCalc  formulas" } else { "IronCalc  values" };
    Text::with_baseline(title, Point::new(1, 0), inverted, Baseline::Top)
        .draw(lcd)
        .ok();

    for row in 1..=INPUTS.len() as i32 {
        let content = if show_formulas {
            model.get_localized_cell_content(0, row, 1)?
        } else {
            model.get_formatted_cell_value(0, row, 1)?
        };
        let mut line = format!("A{} {}", row, content);
        if line.chars().count() > LINE_CHARS {
            line = line.chars().take(LINE_CHARS - 1).collect::<String>() + "~";
        }
        let y = 1 + row * 6;
        Text::with_baseline(&line, Point::new(1, y), text, Baseline::Top)
            .draw(lcd)
            .ok();
    }

    Text::with_baseline(
        "S1: A1+1    S2: values/formulas",
        Point::new(1, 58),
        text,
        Baseline::Top,
    )
    .draw(lcd)
    .ok();
    lcd.flush();
    Ok(())
}

#[main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    esp_alloc::heap_allocator!(size: HEAP_SIZE);
    ironcalc_base::platform::set_clock(uptime_ms);
    let delay = Delay::new();

    // Display shield wiring: see the shield README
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

    println!("IronCalc on ESP32-C6");
    lcd.init();
    println!("display: all pixels on for 1 s");
    lcd.all_pixels_on(true);
    delay.delay_millis(1000);
    lcd.all_pixels_on(false);

    let mut model = match build_model() {
        Ok(m) => m,
        Err(e) => panic!("error: {}", e),
    };
    print_sheet(&model).ok();
    let mut show_formulas = false;
    let mut a1: i64 = 21;
    if let Err(e) = draw_sheet(&mut lcd, &model, show_formulas) {
        println!("error: {}", e);
    }

    let (mut s1_was, mut s2_was) = (false, false);
    loop {
        let (s1_now, s2_now) = (s1.is_low(), s2.is_low());
        let mut changed = false;
        if s1_now && !s1_was {
            a1 += 1;
            let start = uptime_ms();
            if let Err(e) = model.set_user_input(0, 1, 1, a1.to_string()) {
                println!("error: {}", e);
            }
            model.evaluate();
            println!("S1: A1 = {}, evaluate {} ms", a1, uptime_ms() - start);
            changed = true;
        }
        if s2_now && !s2_was {
            show_formulas = !show_formulas;
            println!("S2: showing {}", if show_formulas { "formulas" } else { "values" });
            changed = true;
        }
        if changed {
            if let Err(e) = draw_sheet(&mut lcd, &model, show_formulas) {
                println!("error: {}", e);
            }
        }
        s1_was = s1_now;
        s2_was = s2_now;
        delay.delay_millis(20); // debounce
    }
}
