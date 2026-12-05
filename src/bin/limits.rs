//! Measures what fits on the device: cells per kilobyte of heap, evaluation
//! time, stack used by long dependency chains and by deeply nested formulas.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use esp_backtrace as _;
use esp_hal::{main, time::Instant};
use esp_println::println;
use ironcalc_base::Model;

esp_bootloader_esp_idf::esp_app_desc!();

const HEAP_SIZE: usize = 300 * 1024;
const RECLAIMED_HEAP_SIZE: usize = 64 * 1024;
/// Stop filling a sheet when less than this is free
const RESERVE: usize = 48 * 1024;
const COLUMNS: i32 = 10;
const PAINT: u32 = 0xA5A5_A5A5;
/// Leave the bottom of the stack alone: esp-hal keeps its guard word there
const PAINT_SKIP: usize = 8 * 1024;

extern "C" {
    static _stack_start: u8;
    static _stack_end: u8;
}

fn stack_top() -> usize {
    core::ptr::addr_of!(_stack_start) as usize
}

fn stack_bottom() -> usize {
    core::ptr::addr_of!(_stack_end) as usize
}

/// Fills the unused part of the stack with a pattern
#[inline(never)]
fn paint_stack() {
    let marker = 0u32;
    let here = core::ptr::addr_of!(marker) as usize;
    let mut p = (stack_bottom() + PAINT_SKIP) & !3;
    let end = (here - 1024) & !3;
    while p < end {
        unsafe { core::ptr::write_volatile(p as *mut u32, PAINT) };
        p += 4;
    }
}

/// The most stack used since the last `paint_stack`, in bytes
fn stack_peak() -> usize {
    let mut p = (stack_bottom() + PAINT_SKIP) & !3;
    while p < stack_top() {
        if unsafe { core::ptr::read_volatile(p as *const u32) } != PAINT {
            break;
        }
        p += 4;
    }
    stack_top() - p
}

fn ms() -> i64 {
    Instant::now().duration_since_epoch().as_millis() as i64
}

fn used() -> usize {
    esp_alloc::HEAP.used()
}

fn free() -> usize {
    esp_alloc::HEAP.free()
}

fn new_model() -> Result<Model<'static>, String> {
    let mut model = Model::new_empty("limits", "en", "UTC", "en")?;
    model.set_max_evaluation_stack(16 * 1024);
    Ok(model)
}

/// Fills a sheet, ten columns wide, until the heap is nearly full
fn fill(name: &str, cap: usize, content: impl Fn(i32, i32) -> String) -> Result<(), String> {
    println!("--- fill: {} (at most {} cells)", name, cap);
    let mut model = new_model()?;
    let base = used();
    let start = ms();
    let mut cells = 0usize;
    let mut row = 1;
    'outer: loop {
        for column in 1..=COLUMNS {
            model.set_user_input(0, row, column, content(row, column))?;
            cells += 1;
            if cells % 1000 == 0 {
                println!(
                    "  {} cells, heap used {} free {}, {} ms",
                    cells,
                    used(),
                    free(),
                    ms() - start
                );
            }
            if free() < RESERVE || cells >= cap {
                break 'outer;
            }
        }
        row += 1;
    }
    let per_cell = (used() - base) / cells;
    println!(
        "  stopped at {} cells: {} bytes of heap per cell, {} free",
        cells,
        per_cell,
        free()
    );
    paint_stack();
    let start = ms();
    model.evaluate();
    println!(
        "  evaluate: {} ms, heap used {} free {}, heap peak so far {}, stack peak {}",
        ms() - start,
        used(),
        free(),
        esp_alloc::HEAP.stats().max_usage,
        stack_peak()
    );
    println!(
        "  A1 = {}, last row A = {}",
        model.get_formatted_cell_value(0, 1, 1)?,
        model.get_formatted_cell_value(0, row, 1)?
    );
    Ok(())
}

/// A1 = 1, A2 = A1+1, ... evaluated from the far end
fn chain(length: i32) -> Result<bool, String> {
    let mut model = new_model()?;
    model.set_user_input(0, 1, 1, "1".to_string())?;
    for row in 2..=length {
        model.set_user_input(0, row, 1, format!("=A{}+1", row - 1))?;
        if free() < RESERVE {
            println!("  chain {}: out of heap at row {}", length, row);
            return Ok(false);
        }
    }
    paint_stack();
    let start = ms();
    model.evaluate();
    println!(
        "  chain {}: {} ms, result {}, stack peak {}, heap used {}",
        length,
        ms() - start,
        model.get_formatted_cell_value(0, length, 1)?,
        stack_peak(),
        used()
    );
    Ok(true)
}

/// =ABS(ABS(ABS(...1...)))
fn nest(depth: usize) -> Result<(), String> {
    println!("  nest {}: starting", depth);
    let mut model = new_model()?;
    let mut formula = String::from("=");
    for _ in 0..depth {
        formula.push_str("ABS(");
    }
    formula.push('1');
    for _ in 0..depth {
        formula.push(')');
    }
    paint_stack();
    let result = model.set_user_input(0, 1, 1, formula);
    let parse_peak = stack_peak();
    if let Err(e) = result {
        println!("  nest {}: rejected: {}", depth, e);
        return Ok(());
    }
    paint_stack();
    model.evaluate();
    println!(
        "  nest {}: result {}, stack peak parse {} evaluate {}",
        depth,
        model.get_formatted_cell_value(0, 1, 1)?,
        parse_peak,
        stack_peak()
    );
    Ok(())
}

fn run() -> Result<(), String> {
    println!(
        "heap {} bytes, stack {} bytes",
        free(),
        stack_top() - stack_bottom()
    );
    {
        paint_stack();
        let start = ms();
        let model = new_model()?;
        println!(
            "empty model: {} ms, heap used {}, stack peak {}",
            ms() - start,
            used(),
            stack_peak()
        );
        drop(model);
        println!("after drop: heap used {}", used());
    }

    let formulas = |row: i32, column: i32| {
        if column == 1 {
            format!("{}", row)
        } else {
            format!("=$A{}*{}+1", row, column)
        }
    };
    for cap in [1500] {
        fill("formulas", cap, formulas)?;
    }

    println!("--- dependency chains");
    for length in [100, 250, 500, 1000, 1500] {
        if !chain(length)? {
            break;
        }
    }

    fill("numbers", 100_000, |row, column| format!("{}.5", row * 10 + column))?;
    fill("unique strings", 100_000, |row, column| format!("item-{:05}-{}", row, column))?;
    fill("repeated strings", 100_000, |_, column| format!("label {}", column))?;

    println!("--- nested formulas (may crash: last test)");
    for depth in [8, 16, 32, 64, 128, 256, 512, 1024] {
        nest(depth)?;
    }
    Ok(())
}

#[main]
fn main() -> ! {
    let _peripherals = esp_hal::init(esp_hal::Config::default());
    esp_alloc::heap_allocator!(size: HEAP_SIZE);
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: RECLAIMED_HEAP_SIZE);
    ironcalc_base::platform::set_clock(ms);

    println!("IronCalc limits on ESP32-C6");
    match run() {
        Ok(()) => println!("ALL DONE"),
        Err(e) => println!("error: {}", e),
    }
    loop {}
}
