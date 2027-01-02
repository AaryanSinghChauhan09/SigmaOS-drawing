#![forbid(unsafe_code)]

//! SigmaOS-drawing — CLI entry point.
//!
//! A .sdwg document is the working file; most commands load → mutate → save.
//!
//! Commands:
//!   sigmaos-drawing new FILE W H
//!   sigmaos-drawing info FILE
//!   sigmaos-drawing stroke FILE "x,y x,y ..." [--color C] [--width N] [--layer N]
//!   sigmaos-drawing line FILE X1,Y1 X2,Y2 [--color C] [--width N] [--layer N]
//!   sigmaos-drawing rect FILE X,Y,W,H [--fill C] [--stroke C] [--width N] [--layer N]
//!   sigmaos-drawing ellipse FILE X,Y,W,H [same shape opts]
//!   sigmaos-drawing text FILE X,Y "content" [--size N] [--color C] [--layer N]
//!   sigmaos-drawing layer-add FILE NAME
//!   sigmaos-drawing layer-select FILE N
//!   sigmaos-drawing layer-hide FILE N | layer-show FILE N
//!   sigmaos-drawing layer-clear FILE N
//!   sigmaos-drawing undo FILE
//!   sigmaos-drawing export FILE OUT.svg
//!   sigmaos-drawing demo [OUT.svg]
//!   sigmaos-drawing --help

use sigmaos_drawing_lib as sd;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn usage() -> &'static str {
    "usage:\n\
     \x20 sigmaos-drawing new FILE W H\n\
     \x20 sigmaos-drawing info FILE\n\
     \x20 sigmaos-drawing stroke FILE \"x,y x,y ...\" [--color C] [--width N] [--layer N]\n\
     \x20 sigmaos-drawing line FILE X1,Y1 X2,Y2 [opts]\n\
     \x20 sigmaos-drawing rect FILE X,Y,W,H [--fill C] [--stroke C] [opts]\n\
     \x20 sigmaos-drawing ellipse FILE X,Y,W,H [opts]\n\
     \x20 sigmaos-drawing text FILE X,Y \"content\" [--size N] [--color C] [opts]\n\
     \x20 sigmaos-drawing layer-add FILE NAME | layer-select FILE N\n\
     \x20 sigmaos-drawing layer-hide FILE N | layer-show FILE N | layer-clear FILE N\n\
     \x20 sigmaos-drawing undo FILE\n\
     \x20 sigmaos-drawing export FILE OUT.svg\n\
     \x20 sigmaos-drawing demo [OUT.svg]\n\
     \x20 sigmaos-drawing --help"
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-drawing: {msg}");
    ExitCode::FAILURE
}

fn load(path: &Path) -> Result<sd::Canvas, ExitCode> {
    sd::load_sdwg(path).map_err(|e| {
        eprintln!("sigmaos-drawing: {e}");
        ExitCode::FAILURE
    })
}

fn save(c: &sd::Canvas, path: &Path) -> Result<(), ExitCode> {
    sd::save_sdwg(c, path).map_err(|e| {
        eprintln!("sigmaos-drawing: {e}");
        ExitCode::FAILURE
    })
}

/// Common draw opts: --color/--fill/--stroke/--width/--size/--layer.
struct Opts {
    color: Option<String>,
    fill: Option<String>,
    stroke: Option<String>,
    width: f64,
    size: f64,
    layer: Option<usize>,
}

fn parse_opts(args: &[String], start: usize) -> Result<(Opts, usize), ExitCode> {
    let mut o = Opts {
        color: None,
        fill: None,
        stroke: None,
        width: 2.0,
        size: 16.0,
        layer: None,
    };
    let mut i = start;
    while i < args.len() {
        let need = |i: usize| -> Result<&String, ExitCode> {
            args.get(i).ok_or_else(|| {
                eprintln!("sigmaos-drawing: {} needs a value", args[i - 1]);
                ExitCode::FAILURE
            })
        };
        match args[i].as_str() {
            "--color" | "-c" => {
                i += 1;
                o.color = Some(need(i)?.clone());
            }
            "--fill" => {
                i += 1;
                o.fill = Some(need(i)?.clone());
            }
            "--stroke" => {
                i += 1;
                o.stroke = Some(need(i)?.clone());
            }
            "--width" | "-w" => {
                i += 1;
                o.width = need(i)?.parse().unwrap_or(-1.0);
            }
            "--size" => {
                i += 1;
                o.size = need(i)?.parse().unwrap_or(-1.0);
            }
            "--layer" | "-l" => {
                i += 1;
                o.layer = Some(need(i)?.parse().unwrap_or(usize::MAX));
            }
            other => return Err(fail(format!("unknown option: {other}"))),
        }
        i += 1;
    }
    Ok((o, i))
}

fn apply_layer(c: &mut sd::Canvas, o: &Opts) -> Result<(), ExitCode> {
    if let Some(n) = o.layer {
        c.select_layer(n).map_err(fail)?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprintln!("{}", usage());
        return ExitCode::FAILURE;
    };
    match cmd.as_str() {
        "new" => {
            if args.len() < 4 {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            }
            let w: u32 = match args[2].parse() {
                Ok(v) => v,
                Err(_) => return fail(format!("bad width: {}", args[2])),
            };
            let h: u32 = match args[3].parse() {
                Ok(v) => v,
                Err(_) => return fail(format!("bad height: {}", args[3])),
            };
            let c = match sd::Canvas::new(w, h) {
                Ok(c) => c,
                Err(e) => return fail(e),
            };
            match save(&c, Path::new(&args[1])) {
                Ok(()) => {
                    println!("created {} ({}x{})", args[1], w, h);
                    ExitCode::SUCCESS
                }
                Err(c2) => c2,
            }
        }
        "info" => {
            if args.len() < 2 {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            }
            let c = match load(Path::new(&args[1])) {
                Ok(c) => c,
                Err(c2) => return c2,
            };
            println!("file:      {}", args[1]);
            println!("size:      {}x{}", c.width, c.height);
            println!("layers:    {}", c.layers.len());
            for (i, l) in c.layers.iter().enumerate() {
                println!(
                    "  [{}]{} {} — {} objects, opacity {}",
                    i,
                    if i == c.active { "*" } else { " " },
                    l.name,
                    l.objects.len(),
                    l.opacity
                );
            }
            println!("objects:   {} (visible layers)", c.object_count());
            ExitCode::SUCCESS
        }
        "stroke" | "line" | "rect" | "ellipse" | "text" => {
            // positional arity: stroke/rect/ellipse=1, line/text=2
            let need_args = if cmd == "line" || cmd == "text" { 4 } else { 3 };
            if args.len() < need_args {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            }
            let file = PathBuf::from(&args[1]);
            let (o, _) = match parse_opts(&args, need_args) {
                Ok(v) => v,
                Err(c) => return c,
            };
            let mut c = match load(&file) {
                Ok(c) => c,
                Err(c2) => return c2,
            };
            if let Err(c2) = apply_layer(&mut c, &o) {
                return c2;
            }
            let color = o.color.clone().unwrap_or_else(|| "#000000".into());
            let result = match cmd.as_str() {
                "stroke" => sd::stroke(&args[2], &color, o.width),
                "line" => sd::line(&args[2], &args[3], &color, o.width),
                "rect" | "ellipse" => sd::shape(
                    cmd,
                    &args[2],
                    o.fill.as_deref().or(o.color.as_deref()),
                    o.stroke.as_deref().or(o.color.as_deref()),
                    o.width,
                ),
                "text" => sd::text(&args[2], &args[3], o.size, &color),
                _ => unreachable!(),
            };
            let obj = match result {
                Ok(o) => o,
                Err(e) => return fail(e),
            };
            if let Err(e) = c.add(obj) {
                return fail(e);
            }
            match save(&c, &file) {
                Ok(()) => {
                    println!("added {} to {}", cmd, file.display());
                    ExitCode::SUCCESS
                }
                Err(c2) => c2,
            }
        }
        "layer-add" => {
            if args.len() < 3 {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            }
            let file = PathBuf::from(&args[1]);
            let mut c = match load(&file) {
                Ok(c) => c,
                Err(c2) => return c2,
            };
            match c.add_layer(&args[2]) {
                Ok(i) => {
                    if let Err(c2) = save(&c, &file) {
                        return c2;
                    }
                    println!("layer {} added (active)", i);
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "layer-select" | "layer-hide" | "layer-show" | "layer-clear" => {
            if args.len() < 3 {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            }
            let file = PathBuf::from(&args[1]);
            let idx: usize = match args[2].parse() {
                Ok(v) => v,
                Err(_) => return fail(format!("bad layer index: {}", args[2])),
            };
            let mut c = match load(&file) {
                Ok(c) => c,
                Err(c2) => return c2,
            };
            let r = match cmd.as_str() {
                "layer-select" => c.select_layer(idx).map(|_| ()),
                "layer-hide" => c.set_visible(idx, false),
                "layer-show" => c.set_visible(idx, true),
                "layer-clear" => c.clear_layer(idx),
                _ => unreachable!(),
            };
            if let Err(e) = r {
                return fail(e);
            }
            match save(&c, &file) {
                Ok(()) => ExitCode::SUCCESS,
                Err(c2) => c2,
            }
        }
        "undo" => {
            if args.len() < 2 {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            }
            let file = PathBuf::from(&args[1]);
            let mut c = match load(&file) {
                Ok(c) => c,
                Err(c2) => return c2,
            };
            // CLI undo removes the last drawn object — history doesn't
            // persist across process invocations.
            match c.pop_last_object() {
                Ok(_) => match save(&c, &file) {
                    Ok(()) => {
                        println!("removed last object");
                        ExitCode::SUCCESS
                    }
                    Err(c2) => c2,
                },
                Err(e) => fail(e),
            }
        }
        "export" => {
            if args.len() < 3 {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            }
            let c = match load(Path::new(&args[1])) {
                Ok(c) => c,
                Err(c2) => return c2,
            };
            let out = PathBuf::from(&args[2]);
            match c.save_svg(&out) {
                Ok(()) => {
                    println!("exported {} -> {}", args[1], out.display());
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "demo" => {
            let mut c = match sd::Canvas::new(640, 480) {
                Ok(c) => c,
                Err(e) => return fail(e),
            };
            let _ = c.add(
                sd::shape(
                    "rect",
                    "40,40,200,120",
                    Some("#3498db"),
                    Some("#1a5276"),
                    3.0,
                )
                .unwrap(),
            );
            let _ =
                c.add(sd::shape("ellipse", "300,60,160,160", Some("#e74c3c"), None, 0.0).unwrap());
            let _ = c.add(sd::line("40,300", "600,300", "#2c3e50", 4.0).unwrap());
            let _ = c.add(sd::stroke("100,350 200,380 300,350 400,390", "#27ae60", 5.0).unwrap());
            let _ = c.add(sd::text("50,430", "SigmaOS drawing demo", 28.0, "#8e44ad").unwrap());
            let _ = c.add_layer("Annotations");
            let _ = c.add(sd::text("50,60", "layer 2", 20.0, "#7f8c8d").unwrap());
            let svg = c.to_svg();
            if let Some(out) = args.get(1) {
                match std::fs::write(out, &svg) {
                    Ok(()) => println!("demo written to {out}"),
                    Err(e) => return fail(format!("{out}: {e}")),
                }
            } else {
                println!("{svg}");
            }
            ExitCode::SUCCESS
        }
        "-h" | "--help" | "help" => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("sigmaos-drawing: unknown command: {other}\n{}", usage());
            ExitCode::FAILURE
        }
    }
}
