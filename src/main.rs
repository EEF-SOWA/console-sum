use nih_plug::prelude::*;

use console_sum::ConsoleSum;

fn main() {
    console_sum::STANDALONE.store(true, std::sync::atomic::Ordering::Relaxed);
    nih_export_standalone::<ConsoleSum>();
}
