//! Shield check without tools.
//!
//! 1. Reads GPIO21, 22 and 23 with pull-ups and prints every change: the
//!    shield's S1/S2 buttons short their line to GND, so pressing them proves
//!    those wires work and that JP3 is plugged the right way round.
//! 2. Every 5 s sends the init sequence from the kit's book (chapter 2) with
//!    "all pixels on", bit-banged on CS=18, A0=19, RST=20, SCL=6, SDA=7.
//!
//! Run with `cargo run --release --bin shield_check`.

#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::{
    delay::Delay,
    gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull},
    main,
    time::{Duration, Instant},
};
use esp_println::println;

esp_bootloader_esp_idf::esp_app_desc!();

struct Lcd<'d> {
    sck: Output<'d>,
    mosi: Output<'d>,
    cs: Output<'d>,
    a0: Output<'d>,
    rst: Output<'d>,
    delay: Delay,
}

impl Lcd<'_> {
    fn command(&mut self, bytes: &[u8]) {
        self.a0.set_low();
        self.cs.set_low();
        self.delay.delay_micros(10);
        for &byte in bytes {
            for bit in (0..8).rev() {
                self.mosi.set_level(if byte & (1 << bit) != 0 {
                    Level::High
                } else {
                    Level::Low
                });
                self.delay.delay_micros(10);
                self.sck.set_high();
                self.delay.delay_micros(10);
                self.sck.set_low();
            }
        }
        self.delay.delay_micros(10);
        self.cs.set_high();
    }

    /// The kit's sequence (book, chapter 2), plus hardware reset first and
    /// 0xA5 (all pixels on) instead of 0xA4 at the end.
    fn init_all_on(&mut self) {
        self.cs.set_high();
        self.rst.set_low();
        self.delay.delay_millis(10);
        self.rst.set_high();
        self.delay.delay_millis(10);
        self.command(&[
            0xA0, 0xC8, 0xA6, 0xA2, 0x2F, 0xF8, 0x00, 0x27, 0x81, 0x18, 0xAC, 0x00, 0xA5, 0xAF,
        ]);
    }
}

#[main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    let delay = Delay::new();
    let out = OutputConfig::default();
    let mut lcd = Lcd {
        sck: Output::new(p.GPIO6, Level::Low, out),
        mosi: Output::new(p.GPIO7, Level::Low, out),
        cs: Output::new(p.GPIO18, Level::High, out),
        a0: Output::new(p.GPIO19, Level::Low, out),
        rst: Output::new(p.GPIO20, Level::High, out),
        delay,
    };
    let pull_up = InputConfig::default().with_pull(Pull::Up);
    let inputs = [
        (21u8, Input::new(p.GPIO21, pull_up)),
        (22, Input::new(p.GPIO22, pull_up)),
        (23, Input::new(p.GPIO23, pull_up)),
    ];

    println!("Shield check: press S1 and S2 on the shield, one at a time");
    let mut last = [true; 3];
    for (i, (gpio, pin)) in inputs.iter().enumerate() {
        last[i] = pin.is_high();
        println!(
            "GPIO{} starts {}",
            gpio,
            if last[i] { "high (released)" } else { "LOW (pressed or shorted to GND)" }
        );
    }

    let mut next_init = Instant::now();
    loop {
        for (i, (gpio, pin)) in inputs.iter().enumerate() {
            let now = pin.is_high();
            if now != last[i] {
                println!(
                    "GPIO{} {}",
                    gpio,
                    if now { "released" } else { "PRESSED" }
                );
                last[i] = now;
            }
        }
        if Instant::now() >= next_init {
            lcd.init_all_on();
            next_init = Instant::now() + Duration::from_secs(5);
        }
        delay.delay_millis(20); // also debounces
    }
}
