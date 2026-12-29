//! `cargo run --example try -- FILE...`: lyrics with how they are sung. What someone typed by ear is in FILE.sung, if anywhere.
fn main() {
    let start = std::time::Instant::now();
    let readings = acomusic_romanize::Readings::new(include_bytes!("../data/japanese-1.bin")).expect("the dictionary");
    eprintln!("read in {:?}", start.elapsed());
    for file in std::env::args().skip(1) {
        let text = std::fs::read_to_string(&file).expect("a file");
        let scripts = acomusic_romanize::Scripts::of(text.lines());
        let start = std::time::Instant::now();
        let sung = scripts.romanize(text.lines(), Some(&readings), std::fs::read_to_string(format!("{file}.sung")).ok().map(|s| acomusic_romanize::Sung::new(&s)));
        println!("\n## {file} {scripts:?} {:?}", start.elapsed());
        for (line, sung) in text.lines().zip(sung) { println!("{line}\n    {sung}") }
    }
}
