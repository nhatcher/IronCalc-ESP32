//! Wiring scan for the ST7565R display shield.
//!
//! Tries every assignment of CS/A0/RST to GPIO18/19/20 and of SCL/SDA to
//! GPIO6/7 (12 combinations). For each one it initialises the display and
//! turns all pixels on at a few contrast values. When the screen darkens,
//! the serial line printed just before tells which wiring is the real one.
//! Run with `cargo run --release --bin display_scan`.

#![no_std]
#![no_main]

use esp_backtrace as _;
use esp_hal::{
    delay::Delay,
    gpio::{Level, Output, OutputConfig},
    main,
};
use esp_println::println;

esp_bootloader_esp_idf::esp_app_desc!();

const CTRL_GPIOS: [u8; 3] = [18, 19, 20];
const SPI_GPIOS: [u8; 2] = [6, 7];
const PERMS: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

struct Bus<'d> {
    ctrl: [Output<'d>; 3],
    spi: [Output<'d>; 2],
    delay: Delay,
    // indices into ctrl / spi
    cs: usize,
    a0: usize,
    rst: usize,
    sck: usize,
    mosi: usize,
}

impl Bus<'_> {
    fn send(&mut self, is_data: bool, bytes: &[u8]) {
        let (a0, cs, sck, mosi) = (self.a0, self.cs, self.sck, self.mosi);
        self.ctrl[a0].set_level(if is_data { Level::High } else { Level::Low });
        self.ctrl[cs].set_low();
        self.delay.delay_micros(10);
        for &byte in bytes {
            for bit in (0..8).rev() {
                self.spi[mosi].set_level(if byte & (1 << bit) != 0 {
                    Level::High
                } else {
                    Level::Low
                });
                self.delay.delay_micros(10);
                self.spi[sck].set_high();
                self.delay.delay_micros(10);
                self.spi[sck].set_low();
            }
        }
        self.delay.delay_micros(10);
        self.ctrl[cs].set_high();
    }

    fn command(&mut self, bytes: &[u8]) {
        self.send(false, bytes);
    }

    fn idle(&mut self) {
        for p in self.ctrl.iter_mut() {
            p.set_high();
        }
        for p in self.spi.iter_mut() {
            p.set_low();
        }
    }

    fn init(&mut self) {
        self.idle();
        let rst = self.rst;
        self.ctrl[rst].set_low();
        self.delay.delay_millis(5);
        self.ctrl[rst].set_high();
        self.delay.delay_millis(5);
        self.command(&[0xE2]);
        self.delay.delay_millis(5);
        self.command(&[0xA2, 0xA0, 0xC8, 0x40]);
        for power in [0x2C, 0x2E, 0x2F] {
            self.command(&[power]);
            self.delay.delay_millis(50);
        }
        self.command(&[0x25, 0x81, 0x20]);
        self.command(&[0xA5, 0xA6, 0xAF]); // all pixels on, display on
    }
}

#[main]
fn main() -> ! {
    let p = esp_hal::init(esp_hal::Config::default());
    let delay = Delay::new();
    let out = OutputConfig::default();
    let mut bus = Bus {
        ctrl: [
            Output::new(p.GPIO18, Level::High, out),
            Output::new(p.GPIO19, Level::High, out),
            Output::new(p.GPIO20, Level::High, out),
        ],
        spi: [
            Output::new(p.GPIO6, Level::Low, out),
            Output::new(p.GPIO7, Level::Low, out),
        ],
        delay,
        cs: 0,
        a0: 1,
        rst: 2,
        sck: 0,
        mosi: 1,
    };

    println!("ST7565 wiring scan");
    let mut round = 1u32;
    loop {
        println!();
        println!("=== round {} === watch for the screen going dark", round);
        let mut n = 1;
        for swap in [false, true] {
            for perm in PERMS {
                bus.cs = perm[0];
                bus.a0 = perm[1];
                bus.rst = perm[2];
                bus.sck = if swap { 1 } else { 0 };
                bus.mosi = if swap { 0 } else { 1 };
                println!(
                    "combo {:2}: CS=GPIO{} A0=GPIO{} RST=GPIO{} SCL=GPIO{} SDA=GPIO{}",
                    n,
                    CTRL_GPIOS[bus.cs],
                    CTRL_GPIOS[bus.a0],
                    CTRL_GPIOS[bus.rst],
                    SPI_GPIOS[bus.sck],
                    SPI_GPIOS[bus.mosi]
                );
                bus.init();
                for volume in [0x10u8, 0x20, 0x30, 0x3F] {
                    bus.command(&[0x81, volume]);
                    delay.delay_millis(700);
                }
                // display off before the next attempt
                bus.command(&[0xAE, 0xA4]);
                bus.idle();
                delay.delay_millis(800);
                n += 1;
            }
        }
        println!("round done, restarting in 3 s");
        delay.delay_millis(3000);
        round += 1;
    }
}
