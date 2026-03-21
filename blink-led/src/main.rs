#![no_std]
#![no_main]

use cortex_m_rt::entry;
use cortex_m::asm::nop;
use panic_halt as _;

#[entry]
fn main() -> ! {
    unsafe{
        // first activate peripheral clock
        // RCC memory adresses: 0x4002 3800 - 0x4002 3BFF
        // AHB1ENR offset: 0x30
        // => 0x4002 38300
        // 4 byte register
        // GPIOC: bit 2
        // => put 0x0000 0004 at register 0x4002 3830
        core::ptr::write_volatile(0x4002_3830 as *mut u32, 0x0000_0004);
        
        // set LED to output with general purpose io
        // LED is C13 -> GPIOC MODER 13
        // GPIOC mem adresses: 0x4002 0800 - 0x4002 0BFF
        // GPIOC_MODER offset: 0x00
        // MODER13: bits 26, 27 
        // activate by setting to output => 01 
        // => set bit 26 => 0x0400 0000
        // => put 0x0400 0000 at register 0x4002 0800
        core::ptr::write_volatile(0x4002_0800 as *mut u32, 0x0400_0000);
        
        loop{
            // drive PC13 high / low to turn LED off and on
            // ODR : output data register
            // GPIOx_ODR: 0x14 offset => 0x4002 0814
            // ODR13: bit 13
            // set 0x0000 2000 -> drive high -> LED off
            // set 0x0000 0000 -> drive loq -> LED on
            
            // turn on
            core::ptr::write_volatile(0x4002_0814 as *mut u32, 0x0000_0000);
            
            // delay
            for _ in 0..500_000{
                nop()
            }
            
            // turn off
            core::ptr::write_volatile(0x4002_0814 as *mut u32, 0x0000_2000);
            for _ in 0..500_000{
                nop()
            }
        }
    }
}






