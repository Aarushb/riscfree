// Copyright (c) 2026 Aarush Bhat
// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//! Spike 2 probe: which speech backends can Prism reach on this machine,
//! and does an utterance actually go out? Prints backend facts to stdout,
//! then speaks two short phrases (the second interrupts the first).
//!
//! Run with: cargo run -p speech --example probe --features prism

#[cfg(feature = "prism")]
fn main() {
    use speech::Speaker;
    let known = speech::PrismSpeaker::known_backends();
    println!("prism knows these backends: {}", known.join(", "));
    match speech::PrismSpeaker::connect() {
        Some(mut speaker) => {
            println!("active backend: {}", speaker.backend_name());
            println!("saying a short phrase...");
            speaker.speak("RISC-Free speech probe. Prism is working.", false);
            std::thread::sleep(std::time::Duration::from_millis(2500));
            speaker.speak("Second phrase, interrupting.", true);
            std::thread::sleep(std::time::Duration::from_millis(1500));
            speaker.stop();
            println!("probe done");
        }
        None => {
            println!("no prism backend available");
            std::process::exit(1);
        }
    }
}

#[cfg(not(feature = "prism"))]
fn main() {
    println!("built without the prism feature");
}
