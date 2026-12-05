#![no_std]
#![no_main]

extern crate alloc;

use alloc::string::{String, ToString};
use esp_backtrace as _;
use esp_hal::{main, time::Instant};
use esp_println::println;
use ironcalc_base::Model;

esp_bootloader_esp_idf::esp_app_desc!();

const HEAP_SIZE: usize = 300 * 1024;

fn uptime_ms() -> i64 {
    Instant::now().duration_since_epoch().as_millis() as i64
}

fn run() -> Result<(), String> {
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

    let inputs = [
        "21",
        "=A1*2",
        "=SUM(A1:A2)+SQRT(16)",
        "=CONCATENATE(\"Hello from \", \"IronCalc\")",
        "=SIN(PI()/6)",
        "=NORM.DIST(1,0,1,TRUE)",
        "=TEXT(1234.5,\"#,##0.00\")",
        "=IF(ISNUMBER(SEARCH(\"calc\",A4)),\"found\",\"no\")",
    ];
    let start = uptime_ms();
    for (i, input) in inputs.iter().enumerate() {
        model.set_user_input(0, i as i32 + 1, 1, input.to_string())?;
    }
    model.evaluate();
    println!("evaluate: {} ms", uptime_ms() - start);

    for (i, input) in inputs.iter().enumerate() {
        let value = model.get_formatted_cell_value(0, i as i32 + 1, 1)?;
        println!("A{}: {}  ->  {}", i + 1, input, value);
    }
    println!("heap used after evaluate: {} bytes", esp_alloc::HEAP.used());
    Ok(())
}

#[main]
fn main() -> ! {
    let _peripherals = esp_hal::init(esp_hal::Config::default());
    esp_alloc::heap_allocator!(size: HEAP_SIZE);
    ironcalc_base::platform::set_clock(uptime_ms);

    println!("IronCalc on ESP32-C6");
    match run() {
        Ok(()) => println!("done"),
        Err(e) => println!("error: {}", e),
    }
    loop {
        let t = Instant::now();
        while t.elapsed() < esp_hal::time::Duration::from_secs(5) {}
        println!("alive, uptime {} s", uptime_ms() / 1000);
    }
}
