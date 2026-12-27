//! Integration tests for sigmaos-drawing.

use sigmaos_drawing_lib as sd;
use std::fs;
use std::path::PathBuf;

fn tempdir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let d = std::env::temp_dir().join(format!("draw-test-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn color_parse_normalizes() {
    assert_eq!(sd::Color::parse("#abc").unwrap().0, "#aabbcc");
    assert_eq!(sd::Color::parse("a1b2c3").unwrap().0, "#a1b2c3");
    assert_eq!(sd::Color::parse("  #FF8800 ").unwrap().0, "#ff8800");
    assert!(sd::Color::parse("#abcd").is_err());
    assert!(sd::Color::parse("red").is_err());
    assert!(sd::Color::parse("#gggggg").is_err());
}

#[test]
fn canvas_new_validates_size() {
    assert!(sd::Canvas::new(0, 100).is_err());
    assert!(sd::Canvas::new(100, 0).is_err());
    assert!(sd::Canvas::new(20000, 100).is_err());
    let c = sd::Canvas::new(100, 100).unwrap();
    assert_eq!(c.layers.len(), 1);
    assert_eq!(c.layers[0].name, "Background");
}

#[test]
fn add_and_undo_in_memory() {
    let mut c = sd::Canvas::new(100, 100).unwrap();
    let obj = sd::line("0,0", "10,10", "#fff", 1.0).unwrap();
    c.add(obj).unwrap();
    assert_eq!(c.object_count(), 1);
    c.undo().unwrap();
    assert_eq!(c.object_count(), 0);
    assert!(matches!(c.undo(), Err(sd::DrawError::NothingToUndo)));
}

#[test]
fn pop_last_object_prefers_active_layer() {
    let mut c = sd::Canvas::new(100, 100).unwrap();
    c.add(sd::line("0,0", "1,1", "#000", 1.0).unwrap()).unwrap();
    c.add_layer("Top").unwrap();
    c.add(sd::line("2,2", "3,3", "#111", 1.0).unwrap()).unwrap();
    // active = Top → removes its object, not Background's
    c.pop_last_object().unwrap();
    assert_eq!(c.layers[0].objects.len(), 1);
    assert_eq!(c.layers[1].objects.len(), 0);
}

#[test]
fn layer_ops() {
    let mut c = sd::Canvas::new(50, 50).unwrap();
    assert!(c.remove_layer(0).is_err()); // last layer protected
    let i = c.add_layer("Ink").unwrap();
    assert_eq!(i, 1);
    assert!(c.select_layer(9).is_err());
    c.set_visible(0, false).unwrap();
    assert!(!c.layers[0].visible);
}

#[test]
fn geometry_validation() {
    assert!(sd::rect("0,0,-5,10").is_err());
    assert!(sd::rect("0,0,10").is_err());
    assert!(sd::line("0,0", "1,1", "#fff", 0.0).is_err());
    assert!(sd::stroke("0,0", "#fff", 1.0).is_err()); // <2 points
    assert!(sd::shape("rect", "0,0,10,10", None, None, 1.0).is_err()); // no paint
    assert!(sd::shape("pentagon", "0,0,10,10", Some("#fff"), None, 1.0).is_err());
}

#[test]
fn sdwg_round_trip_preserves_everything() {
    let dir = tempdir("rt");
    let f = dir.join("doc.sdwg");
    let mut c = sd::Canvas::new(320, 240).unwrap();
    c.add(sd::shape("rect", "10,10,50,50", Some("#ff0000"), Some("#00ff00"), 2.5).unwrap())
        .unwrap();
    c.add(sd::text("20,200", "quoted \"text\" & <tags>", 14.0, "#0000ff").unwrap())
        .unwrap();
    c.add_layer("My Layer").unwrap();
    c.add(sd::stroke("1,1 2,2 3,3", "#123456", 3.0).unwrap())
        .unwrap();
    sd::save_sdwg(&c, &f).unwrap();

    let c2 = sd::load_sdwg(&f).unwrap();
    assert_eq!(c2.width, 320);
    assert_eq!(c2.height, 240);
    assert_eq!(c2.layers.len(), 2);
    assert_eq!(c2.layers[1].name, "My Layer");
    assert_eq!(c2.layers[0].objects.len(), 2);
    assert_eq!(c2.layers[1].objects.len(), 1);
    assert_eq!(c2.active, 1);
    // object equality
    assert_eq!(c.layers[0].objects, c2.layers[0].objects);
    assert_eq!(c.layers[1].objects, c2.layers[1].objects);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn sdwg_rejects_garbage() {
    let dir = tempdir("bad");
    let f = dir.join("bad.sdwg");
    fs::write(&f, "NOTSDWG\n").unwrap();
    assert!(sd::load_sdwg(&f).is_err());
    fs::write(&f, "SDWG1\ncanvas 10 10\nend\n").unwrap();
    // no layer lines → keeps seeded Background; valid but empty
    let c = sd::load_sdwg(&f).unwrap();
    assert_eq!(c.layers.len(), 1);
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn svg_export_contains_objects() {
    let mut c = sd::Canvas::new(100, 100).unwrap();
    c.add(sd::shape("ellipse", "10,10,80,80", Some("#abc"), None, 0.0).unwrap())
        .unwrap();
    c.add(sd::text("5,95", "hi <b>", 12.0, "#000").unwrap())
        .unwrap();
    let svg = c.to_svg();
    assert!(svg.contains("<svg"));
    assert!(svg.contains("<ellipse"));
    assert!(svg.contains("#aabbcc")); // #abc expanded
    assert!(svg.contains("hi &lt;b&gt;")); // escaped
    assert!(svg.contains("</svg>"));
}

#[test]
fn svg_skips_hidden_layers() {
    let mut c = sd::Canvas::new(100, 100).unwrap();
    c.add(sd::line("0,0", "9,9", "#fff", 1.0).unwrap()).unwrap();
    c.add_layer("Hidden").unwrap();
    c.set_visible(1, false).unwrap();
    c.add(sd::line("1,1", "8,8", "#f00", 1.0).unwrap()).unwrap();
    let svg = c.to_svg();
    // layer-1 group absent; only one polyline/line element
    assert!(!svg.contains("layer-Hidden"));
    assert_eq!(svg.matches("<line").count(), 1);
}

#[test]
fn bounds_and_stats() {
    let mut c = sd::Canvas::new(100, 100).unwrap();
    let o = sd::line("10,20", "50,60", "#fff", 1.0).unwrap();
    let b = o.bounds().unwrap();
    assert_eq!(b.x, 10.0);
    assert_eq!(b.w, 40.0);
    c.add(o).unwrap();
    assert_eq!(c.object_count(), 1);
}
