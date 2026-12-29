use super::*;
use vds_doc::{Color, Rect, TextStyle};

fn document() -> (Document, NodeId, NodeId) {
    let mut doc = Document::new("PDF test");
    let page = doc.add_page("Frames");
    let first = doc.alloc_id();
    let mut node = Node::frame(first, Rect::new(100.0, 200.0, 40.0, 20.0));
    node.fills = vec![Paint::solid(Color::rgb(255, 0, 0))];
    doc.insert(page, node).unwrap();
    let second = doc.alloc_id();
    let mut node = Node::frame(second, Rect::new(900.0, 200.0, 20.0, 40.0));
    node.fills = vec![Paint::solid(Color::rgb(0, 0, 255))];
    doc.insert(page, node).unwrap();
    (doc, first, second)
}

/// Every object, found through the table at the end of the file.
fn objects(pdf: &[u8]) -> Vec<String> {
    let find = |part: &[u8]| pdf.windows(part.len()).rposition(|w| w == part).unwrap() + part.len();
    let at = find(b"\nstartxref\n");
    let start: usize = std::str::from_utf8(&pdf[at..]).unwrap().lines().next().unwrap().parse().unwrap();
    let table = std::str::from_utf8(&pdf[start..]).unwrap();
    let offsets: Vec<usize> = table.lines().skip(3).take_while(|l| l.ends_with(" n ")).map(|l| l[..10].parse().unwrap()).collect();
    let one = |(i, at): (usize, &usize)| {
        let body = &pdf[*at..];
        assert!(body.starts_with(format!("{} 0 obj\n", i + 1).as_bytes()));
        let end = body.windows(8).position(|w| w == b"\nendobj\n").unwrap();
        String::from_utf8_lossy(&body[..end]).into_owned()
    };
    offsets.iter().enumerate().map(one).collect()
}

#[test]
fn pages_have_the_order_and_size_of_the_frames() {
    let (doc, red, blue) = document();
    let pdf = export_pdf(&doc, &[blue, red]).unwrap();
    assert!(pdf.notes.is_empty() && pdf.bytes.starts_with(b"%PDF-1.7") && pdf.bytes.ends_with(b"%%EOF\n"));
    let all = objects(&pdf.bytes);
    assert!(all[0].contains("/MediaBox [0 0 15 30]") && all[1].contains("/MediaBox [0 0 30 15]"));
    assert!(all[2].contains("/Count 2 /Kids [1 0 R 2 0 R ]"));
    assert!(all.iter().any(|o| o.contains(&format!("/Title {}", text("PDF test")))));
}

#[test]
fn what_does_not_fit_is_refused() {
    let (mut doc, red, _) = document();
    assert!(export_pdf(&doc, &[]).is_err());
    assert!(export_pdf(&doc, &[NodeId(u64::MAX)]).is_err());
    assert!(export_pdf(&doc, &[doc.pages[0]]).is_err());
    assert!(export_pdf(&doc, &vec![red; MAX_PAGES + 1]).is_err());
    for size in [f32::NAN, 0.0, 20_000.0] {
        doc.get_mut(red).unwrap().size.x = size;
        assert!(export_pdf(&doc, &[red]).is_err());
    }
}

#[test]
fn a_font_that_may_not_be_embedded_is_not_in_the_file() {
    let marker = vds_render::bundled_fonts().into_iter().find(|f| f.family == "Geist Mono").unwrap();
    let mut data = marker.data.to_vec();
    // The same font under another name and with the flag that forbids embedding.
    let tables = u16::from_be_bytes([data[4], data[5]]) as usize;
    for t in 0..tables {
        let at = 12 + 16 * t;
        let start = u32::from_be_bytes(data[at + 8..at + 12].try_into().unwrap()) as usize;
        let len = u32::from_be_bytes(data[at + 12..at + 16].try_into().unwrap()) as usize;
        match &data[at..at + 4] {
            b"OS/2" => data[start + 8..start + 10].copy_from_slice(&2u16.to_be_bytes()),
            b"name" => {
                let wide: Vec<u8> = "Geist".encode_utf16().flat_map(u16::to_be_bytes).collect();
                let new: Vec<u8> = "Gated".encode_utf16().flat_map(u16::to_be_bytes).collect();
                for i in start..start + len - wide.len() {
                    if data[i..i + wide.len()] == wide {
                        data[i..i + wide.len()].copy_from_slice(&new);
                    }
                }
            }
            _ => {}
        }
    }
    vds_render::register_font(data);
    assert!(vds_render::available_families().iter().any(|f| f == "Gated Mono"));
    let made = |family: &str| {
        let (mut doc, red, _) = document();
        let id = doc.alloc_id();
        let style = TextStyle { font_family: family.into(), fills: vec![Paint::solid(Color::BLACK)], ..Default::default() };
        doc.insert(red, Node::text(id, Rect::new(0.0, 0.0, 30.0, 10.0), "ab", style)).unwrap();
        export_pdf(&doc, &[red]).unwrap()
    };
    let (open, gated) = (made("Geist Mono"), made("Gated Mono"));
    assert!(open.notes.is_empty());
    assert!(gated.notes.len() == 1 && gated.notes[0].contains("Gated Mono"), "{:?}", gated.notes);
    let fonts = |pdf: &Pdf, hidden: bool| objects(&pdf.bytes).iter().filter(|o| o.contains("/FontDescriptor /FontName") && o.contains("-Hidden") == hidden).count();
    assert_eq!((fonts(&open, false), fonts(&open, true)), (1, 0));
    assert_eq!((fonts(&gated, false), fonts(&gated, true)), (0, 1));
}

#[test]
fn only_plain_addresses_become_links() {
    assert_eq!(address(" https://a.test/x(1)\\ü ").as_deref(), Some("https://a.test/x%281%29%5C%C3%BC"));
    assert_eq!(address("mailto:me@a.test").as_deref(), Some("mailto:me@a.test"));
    for bad in ["", "javascript:alert(1)", "file:///etc/passwd", "https:", "https://a b", "https://a\n/Launch", &format!("https://{}", "a".repeat(3000))] {
        assert_eq!(address(bad), None, "{bad}");
    }
}

#[test]
fn damaged_jpegs_are_not_taken_as_they_are() {
    assert_eq!(plain_jpeg(&[0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8, 0, 5, 0, 7, 3]), Some((7, 5, false)));
    assert_eq!(plain_jpeg(&[0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8, 0, 5, 0, 7, 4]), None);
    for end in 0..11 {
        assert_eq!(plain_jpeg(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 2, 0xFF, 0xC0, 0, 11, 8][..end]), None);
    }
}

#[test]
fn a_blurred_group_is_a_picture_of_just_its_part() {
    let (mut doc, red, _) = document();
    let group = doc.alloc_id();
    let mut node = Node::new(group, NodeKind::Group);
    node.effects = vec![Effect::LayerBlur { radius: 1.0, visible: true, progressive: None }];
    doc.insert(red, node).unwrap();
    let id = doc.alloc_id();
    let mut node = Node::rectangle(id, Rect::new(20.0, 8.0, 4.0, 4.0));
    node.fills = vec![Paint::solid(Color::BLACK)];
    doc.insert(group, node).unwrap();
    let all = objects(&export_pdf(&doc, &[red]).unwrap().bytes);
    let width = |o: &String| o.split("/Width ").nth(1)?.split(' ').next()?.parse::<u32>().ok();
    let widths: Vec<u32> = all.iter().filter_map(width).collect();
    assert!(!widths.is_empty() && widths.iter().all(|w| (8..40).contains(w)), "{widths:?}");
}

#[test]
fn a_gradient_with_a_stop_at_no_number_is_still_whole() {
    let (mut doc, red, _) = document();
    let handles = [vds_doc::Vec2::new(0.0, 0.0), vds_doc::Vec2::new(1.0, 0.0), vds_doc::Vec2::new(0.0, 1.0)];
    let stops = vec![GradientStop { pos: f32::NAN, color: Color::BLACK }];
    doc.get_mut(red).unwrap().fills = vec![Paint { kind: PaintKind::LinearGradient { handles, stops }, ..Paint::solid(Color::BLACK) }];
    let all = objects(&export_pdf(&doc, &[red]).unwrap().bytes);
    assert!(all.iter().any(|o| o.contains("/ShadingType 2") && o.contains("/Functions [<< /FunctionType 2")));
}
