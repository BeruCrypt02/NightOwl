use std::sync::OnceLock;

static WIDE: OnceLock<[OwlFrame; 64]> = OnceLock::new();
static SMALL: OnceLock<[OwlFrame; 64]> = OnceLock::new();

struct OwlFrame {
    text: String,
    body: Vec<Vec<std::ops::Range<usize>>>,
}

pub(super) fn art(tick: u64, wide: bool) -> &'static str {
    &frame(tick, wide).text
}

pub(super) fn body_spans(tick: u64, wide: bool) -> &'static [Vec<std::ops::Range<usize>>] {
    &frame(tick, wide).body
}

fn frame(tick: u64, wide: bool) -> &'static OwlFrame {
    let frames = if wide { &WIDE } else { &SMALL };
    &frames.get_or_init(|| {
        let source = if wide {
            include_str!("../../assets/owl-wide-cycle.txt")
        } else {
            include_str!("../../assets/owl-small-cycle.txt")
        };
        let mut records = source.split('\u{c}');
        std::array::from_fn(|_| {
            let (colors, text) = records
                .next()
                .expect("64 bundled owl frames")
                .split_once('\n')
                .expect("owl colors and text");
            let body = colors
                .split(';')
                .map(|row| {
                    row.split(',')
                        .filter(|span| !span.is_empty())
                        .map(|span| {
                            let (start, end) = span.split_once(':').expect("owl color range");
                            start.parse().expect("owl range start")
                                ..end.parse().expect("owl range end")
                        })
                        .collect()
                })
                .collect();
            OwlFrame {
                text: text.into(),
                body,
            }
        })
    })[(tick % 64) as usize]
}
