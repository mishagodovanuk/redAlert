//! Test script. The first argument selects its behaviour.
#![allow(clippy::print_stdout, clippy::panic, reason = "it is a test")]

use std::{
    env, fs,
    io::{BufRead, Write},
    process::{Command, exit},
    thread::sleep,
    time::Duration,
};

fn say(line: &str) {
    println!("{line}");
    let _ = std::io::stdout().flush();
}

fn hear() -> String {
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    line.trim().to_owned()
}

fn forever() -> ! {
    loop {
        sleep(Duration::from_secs(1));
    }
}

fn main() {
    let all: Vec<String> = env::args().skip(1).collect();
    let how = all.first().map_or("", String::as_str);
    if how == "write-later" {
        sleep(Duration::from_millis(3500));
        let _ = fs::write(&all[1], "still there");
        return;
    }
    if how == "deaf" {
        forever();
    }
    let hello = hear();
    if how == "crash-at-once" {
        eprintln!("something: is missing");
        exit(3);
    }
    say(r#"{"type":"ready","protocol":1}"#);
    let run = hear();
    let entity = r#"{"type":"entity","kind":"domain","value":"www.example.com","relation":"subdomain"}"#;
    match how {
        "echo" => {
            let told = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
            say(&format!(r#"{{"type":"log","text":"{}"}}"#, told(&hello)));
            say(&format!(r#"{{"type":"log","text":"{}"}}"#, told(&run)));
            eprintln!("{run}");
            say(entity);
            say(r#"{"type":"done"}"#);
        }
        "environment" => {
            let names: Vec<String> = env::vars().map(|(k, _)| k.replace('"', "")).collect();
            say(&format!(r#"{{"type":"log","text":"{}"}}"#, names.join(" ")));
            say(r#"{"type":"done"}"#);
        }
        "crash" => {
            say(entity);
            eprintln!("Traceback\nValueError: boom");
            exit(7);
        }
        "no-done" => say(entity),
        "bad-line" => {
            say(entity);
            say("hello from print()");
            say(entity);
            forever();
        }
        "flood" => loop {
            say(entity);
        },
        "hang" => {
            say(entity);
            forever();
        }
        "polite" => {
            say(entity);
            let heard = hear();
            say(&format!(
                r#"{{"type":"log","text":"heard {}"}}"#,
                heard.replace('"', "'")
            ));
            let _ = fs::write(&all[1], heard);
            say(r#"{"type":"done"}"#);
        }
        // Leaves a child process behind that writes a file later.
        "child" | "child-and-done" => {
            if let Ok(me) = env::current_exe() {
                let _ = Command::new(me).arg("write-later").arg(&all[1]).spawn();
            }
            say(entity);
            if how == "child" {
                forever();
            }
            say(r#"{"type":"done"}"#);
        }
        _ => {
            say(entity);
            say(r#"{"type":"done"}"#);
        }
    }
}
