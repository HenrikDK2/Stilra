//! Single-thread, pre-faulted XRGB8888 copy microbenchmark.
use std::{hint::black_box, time::Instant};

fn measure(label: &str, width: usize, height: usize, stride: usize, slots: usize) {
    let len = stride * height;
    let src: Vec<u32> = (0..len*slots).map(|i| (i as u32).wrapping_mul(2654435761)).collect();
    let mut dst = vec![0x10203040u32; len*slots];
    let mut ns = Vec::with_capacity(320);
    for i in 0..(2*slots+320) {
        let start = (i%slots)*len;
        let s=black_box(&src[start..start+len]);
        let d=black_box(&mut dst[start..start+len]);
        let t=Instant::now();
        if width==stride {
            d.copy_from_slice(s);
        } else {
            for (dr,sr) in d.chunks_exact_mut(stride).zip(s.chunks_exact(stride)) {
                dr[..width].copy_from_slice(&sr[..width]);
            }
        }
        black_box(&*d);
        let elapsed=t.elapsed().as_nanos();
        if i>=2*slots { ns.push(elapsed); }
    }
    assert_eq!(dst[(slots-1)*len+width-1],src[(slots-1)*len+width-1]);
    for (i,t) in ns.iter().enumerate() { println!("{label},{slots},{i},{t}"); }
}
fn main() {
    println!("case,slots,sample,ns");
    for (label,w,h,stride,stream) in [
        ("frame",5120,1440,5120,4),
        ("rect-packed",800,600,800,48),
        ("rect-pitched",800,600,5120,48),
    ] {
        measure(label,w,h,stride,1);
        measure(label,w,h,stride,stream);
    }
}
