//! Convolution with a long response: every sample of a room's echo is a sum over the last seconds of its sound.
//!
//! Done sample by sample that would be some hundred thousand products each. As the engine has its responses, it is done in blocks: the response is
//! cut into parts of 1,024 samples, each kept as a spectrum, and the sound comes in blocks of as many. The spectrum of a block is made once; the
//! spectrum of the echo is the sum over the last blocks' spectra, each times the part of the response that is as old, and from that comes the
//! block of echo. The transforms are of 2,048 points, for a block's echo reaches into the next one: the second half of what comes back is what is
//! wanted.
use std::arch::x86_64::*;
use std::sync::LazyLock;

/// Samples of a block, and the points of a spectrum, which are pairs of floats. (The one point more that there is, the highest, the engine leaves
/// out.)
pub const BLOCK: usize = 1024;
const POINTS: usize = 2 * BLOCK;
/// The floats of one part of a response, and of a block's spectrum.
pub const PART: usize = POINTS;
/// The engine's responses have half the size they should have for what the transforms make of them.
const SCALE: f32 = 2.0 / POINTS as f32;
/// Less than this is nothing: it is far below what can be heard, and the products of such small numbers are slow.
const SILENCE: f32 = 1e-15;

type Spectrum = [f32; PART];
/// The real parts and the imaginary parts of a transform.
type Parts = [[f32; POINTS]; 2];

pub struct Convolver {
    /// The spectra of the last blocks, one for each part of the response, and whether there was a sound in each.
    spectra: Vec<Spectrum>,
    heard: Vec<bool>,
    /// Which of them is the last block's.
    newest: usize,
    /// Room to work in.
    sums: Box<[Spectrum; 2]>,
    parts: Box<[Parts; 2]>,
}

impl Convolver {
    pub fn new() -> Convolver {
        let (sums, parts) = (Box::new([[0.0; PART]; 2]), Box::new([[[0.0; POINTS]; 2]; 2]));
        Convolver { spectra: Vec::new(), heard: Vec::new(), newest: 0, sums, parts }
    }

    /// Before the first block for a response of `parts` parts: nothing has been heard yet.
    pub fn begin(&mut self, parts: usize) {
        if self.spectra.len() < parts {
            self.spectra.resize(parts, [0.0; PART]);
        }
        self.heard.clear();
        self.heard.resize(parts, false);
        self.newest = 0;
    }

    /// The echo of all blocks so far for the time of the block `sound`, with `response`; from the first sample to the last its strength goes from the
    /// first of `gains` to the second.
    #[target_feature(enable = "avx2,fma")]
    pub fn block(&mut self, response: &[Spectrum], sound: &[f32; BLOCK], gains: [f32; 2]) -> &[f32; BLOCK] {
        let Convolver { spectra, heard, newest, sums, parts } = self;
        let [parts, spare] = &mut **parts;
        let count = heard.len();
        *newest = (*newest + 1) % count.max(1);
        let [real, imaginary] = parts;
        imaginary.fill(0.0);
        real[BLOCK..].fill(0.0);
        for (to, &sample) in real.iter_mut().zip(sound) {
            // (What is not a number would stay in the echo for as long as the response is.)
            *to = if sample.is_finite() && sample.abs() > SILENCE { sample } else { 0.0 };
        }
        if let Some(heard) = heard.get_mut(*newest) {
            *heard = real[..BLOCK].iter().any(|&sample| sample != 0.0);
            if *heard {
                transform(parts, spare);
                let [real, imaginary] = &*parts;
                for (pair, (&real, &imaginary)) in spectra[*newest].chunks_exact_mut(2).zip(real.iter().zip(imaginary)) {
                    pair.copy_from_slice(&[real, imaginary]);
                }
            }
        }
        sums.iter_mut().for_each(|sum| sum.fill(0.0));
        let mut silent = true;
        let (mut some, mut waiting) = ([(&[0.0; PART], &[0.0; PART]); AT_ONCE], 0);
        for (age, part) in response.iter().take(count).enumerate() {
            let at = (*newest + count - age) % count;
            if heard[at] {
                silent = false;
                some[waiting] = (&spectra[at], part);
                waiting += 1;
                if waiting == AT_ONCE {
                    add_products(sums, &some);
                    waiting = 0;
                }
            }
        }
        for one in &some[..waiting] {
            add_products(sums, std::array::from_ref(one));
        }
        if silent {
            spare[1].fill(0.0);
            return spare[1].first_chunk().expect("a block is half the points");
        }
        // Backwards, with real and imaginary parts in each other's places. The sound is real, so the upper half of its spectrum mirrors the lower.
        let [by_real, by_imaginary] = &**sums;
        let [imaginary, real] = parts;
        (real[BLOCK], imaginary[BLOCK]) = (0.0, 0.0);
        for (at, (a, b)) in by_real.chunks_exact(2).zip(by_imaginary.chunks_exact(2)).enumerate() {
            (real[at], imaginary[at]) = (a[0] - b[1], a[1] + b[0]);
            if at > 0 {
                (real[POINTS - at], imaginary[POINTS - at]) = (real[at], -imaginary[at]);
            }
        }
        transform(parts, spare);
        let echo: &mut [f32; BLOCK] = spare[1].first_chunk_mut().expect("a block is half the points");
        let step = (gains[1] - gains[0]) / BLOCK as f32;
        for (at, (to, &sample)) in echo.iter_mut().zip(&parts[1][BLOCK..]).enumerate() {
            *to = sample * SCALE * (gains[0] + step * at as f32);
        }
        echo
    }
}

/// So many parts of a response are added in one go. (A long response is some megabytes with the spectra. Added one by one, the sums would go to memory
/// and come back for each of them.)
const AT_ONCE: usize = 4;

/// Adds the products of sounds' spectra and parts of the response, all pairs of floats, to two sums: the first of those with the sounds' real parts, the
/// second of those with their imaginary parts. (Put together only once in the end, they cost no more than the products.) In their order, so that it is the
/// same to the last bit however many there are at once.
#[target_feature(enable = "avx2,fma")]
fn add_products<const N: usize>([by_real, by_imaginary]: &mut [Spectrum; 2], some: &[(&Spectrum, &Spectrum); N]) {
    for at in (0..PART).step_by(8) {
        // SAFETY: eight floats each, from a multiple of eight below `PART`, which is one.
        unsafe {
            let (real, imaginary) = (by_real.as_mut_ptr().add(at), by_imaginary.as_mut_ptr().add(at));
            let (mut more_real, mut more_imaginary) = (_mm256_loadu_ps(real), _mm256_loadu_ps(imaginary));
            for (sound, response) in some {
                let (sound, response) = (_mm256_loadu_ps(sound.as_ptr().add(at)), _mm256_loadu_ps(response.as_ptr().add(at)));
                more_real = _mm256_fmadd_ps(_mm256_moveldup_ps(sound), response, more_real);
                more_imaginary = _mm256_fmadd_ps(_mm256_movehdup_ps(sound), response, more_imaginary);
            }
            _mm256_storeu_ps(real, more_real);
            _mm256_storeu_ps(imaginary, more_imaginary);
        }
    }
}

/// The turns by a whole, 1/2048th at a time: cosine and minus sine.
static TURNS: LazyLock<[[f32; 2]; POINTS]> = LazyLock::new(|| {
    std::array::from_fn(|at| {
        let (sin, cos) = (at as f64 / POINTS as f64 * std::f64::consts::TAU).sin_cos();
        [cos as f32, -sin as f32]
    })
});

/// The Fourier transform of `x`, unscaled; with real and imaginary parts in each other's places before and after, the one backwards. `y` is room to
/// work in. (Stockham's: every pass writes its results where the next one reads them in order, so nothing has to be sorted. One pass by two and five
/// by four make 2,048.)
#[target_feature(enable = "avx2,fma")]
fn transform(x: &mut Parts, y: &mut Parts) {
    let turns = &*TURNS;
    {
        let ([xr, xi], [yr, yi]) = (&*x, &mut *y);
        for at in 0..BLOCK {
            let (ar, ai, br, bi) = (xr[at], xi[at], xr[at + BLOCK], xi[at + BLOCK]);
            let [cos, sin] = turns[at];
            let (dr, di) = (ar - br, ai - bi);
            (yr[2 * at], yi[2 * at]) = (ar + br, ai + bi);
            (yr[2 * at + 1], yi[2 * at + 1]) = (dr * cos - di * sin, dr * sin + di * cos);
        }
    }
    let (mut from, mut to) = (y, x);
    // `points` still to be transformed in each of `side` rows that lie side by side.
    let (mut points, mut side) = (BLOCK, 2);
    while points > 1 {
        pass(from, to, points / 4, side, turns);
        (from, to) = (to, from);
        (points, side) = (points / 4, side * 4);
    }
    // Six passes: the result is in `x`, where it began.
}

/// A pass by four: `quarter` times four numbers of each of the `side` rows.
#[target_feature(enable = "avx2,fma")]
fn pass([xr, xi]: &Parts, [yr, yi]: &mut Parts, quarter: usize, side: usize, turns: &[[f32; 2]; POINTS]) {
    let every = POINTS / (4 * quarter);
    for p in 0..quarter {
        let [[c1, s1], [c2, s2], [c3, s3]] = [turns[p * every], turns[2 * p * every], turns[3 * p * every]];
        let row = |of: usize| side * (p + of * quarter);
        let (a, b, c, d) = (row(0), row(1), row(2), row(3));
        let (rows_r, rows_i) = (&mut yr[4 * side * p..][..4 * side], &mut yi[4 * side * p..][..4 * side]);
        for q in 0..side {
            let (ar, ai, br, bi) = (xr[a + q], xi[a + q], xr[b + q], xi[b + q]);
            let (cr, ci, dr, di) = (xr[c + q], xi[c + q], xr[d + q], xi[d + q]);
            let (sum_r, sum_i, less_r, less_i) = (ar + cr, ai + ci, ar - cr, ai - ci);
            let (other_r, other_i, turned_r, turned_i) = (br + dr, bi + di, di - bi, br - dr);
            (rows_r[q], rows_i[q]) = (sum_r + other_r, sum_i + other_i);
            let (r, i) = (less_r - turned_r, less_i - turned_i);
            (rows_r[side + q], rows_i[side + q]) = (r * c1 - i * s1, r * s1 + i * c1);
            let (r, i) = (sum_r - other_r, sum_i - other_i);
            (rows_r[2 * side + q], rows_i[2 * side + q]) = (r * c2 - i * s2, r * s2 + i * c2);
            let (r, i) = (less_r + turned_r, less_i + turned_i);
            (rows_r[3 * side + q], rows_i[3 * side + q]) = (r * c3 - i * s3, r * s3 + i * c3);
        }
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;

    /// The parts of a response as the engine has them: the spectrum of each 2,048 samples that begin 1,024 before the part.
    pub fn spectra(response: &[f32]) -> Vec<Spectrum> {
        let part = |at: usize| {
            let (mut x, mut y) = (Box::new([[0.0; POINTS]; 2]), Box::new([[0.0; POINTS]; 2]));
            for i in 0..POINTS {
                let sample = (at * BLOCK + i).checked_sub(BLOCK).and_then(|i| response.get(i));
                x[0][i] = sample.copied().unwrap_or(0.0);
            }
            // SAFETY: the tests need such a processor, as the game does.
            unsafe { transform(&mut x, &mut y) };
            std::array::from_fn(|i| x[i % 2][i / 2])
        };
        (0..response.len().div_ceil(BLOCK) + 1).map(part).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::spectra;
    use super::*;
    use crate::xma::testing::Dice;

    fn noise(dice: &mut Dice) -> f32 {
        dice.below(2001) as f32 / 1000.0 - 1.0
    }

    #[test]
    fn the_transform_is_the_sum_it_stands_for_and_goes_back() {
        let mut dice = Dice(3);
        let mut x: Box<Parts> = Box::new([[0.0; POINTS]; 2]);
        x.iter_mut().flatten().for_each(|x| *x = noise(&mut dice));
        let (before, mut y) = (x.clone(), Box::new([[0.0; POINTS]; 2]));
        // SAFETY: the tests need such a processor, as the game does.
        let mut transform = |x: &mut Parts| unsafe { transform(x, &mut y) };
        transform(&mut x);
        for k in [0, 1, 2, 3, 511, 1023, 1024, 1025, 2047] {
            let (mut real, mut imaginary) = (0.0, 0.0);
            for n in 0..POINTS {
                let (sin, cos) = (-((k * n % POINTS) as f64) / POINTS as f64 * std::f64::consts::TAU).sin_cos();
                let (r, i) = (before[0][n] as f64, before[1][n] as f64);
                (real, imaginary) = (real + r * cos - i * sin, imaginary + r * sin + i * cos);
            }
            assert!((x[0][k] as f64 - real).abs() < 2e-3 && (x[1][k] as f64 - imaginary).abs() < 2e-3, "point {k}");
        }
        let [real, imaginary] = &mut *x;
        std::mem::swap(real, imaginary);
        transform(&mut x);
        for n in 0..POINTS {
            let error = (x[1][n] / POINTS as f32 - before[0][n]).abs().max((x[0][n] / POINTS as f32 - before[1][n]).abs());
            assert!(error < 1e-5, "sample {n}: {error}");
        }
    }

    /// Sample by sample: what the echo is by definition, twice as strong (see [`SCALE`]).
    fn slowly(sound: &[f32], response: &[f32]) -> Vec<f32> {
        let echo = |at: usize| (0..response.len().min(at + 1)).map(|age| sound[at - age] as f64 * response[age] as f64).sum::<f64>();
        (0..sound.len()).map(|at| (2.0 * echo(at)) as f32).collect()
    }
    /// A sound of `blocks` blocks. (Every sample twice, so that nothing is at the highest point of its spectrum, which the engine leaves out.)
    fn sound(dice: &mut Dice, blocks: usize) -> Vec<f32> {
        (0..blocks * BLOCK / 2).flat_map(|_| [noise(dice); 2]).collect()
    }
    fn echo(convolver: &mut Convolver, response: &[Spectrum], sound: &[f32], gains: [f32; 2]) -> Vec<f32> {
        let blocks = sound.as_chunks().0.iter();
        // SAFETY: the tests need such a processor, as the game does.
        blocks.flat_map(|block| unsafe { *convolver.block(response, block, gains) }).collect()
    }
    fn close(a: &[f32], b: &[f32], most: f32) {
        assert_eq!(a.len(), b.len());
        for (at, (a, b)) in a.iter().zip(b).enumerate() {
            assert!((a - b).abs() < most, "sample {at}: {a} is not {b}");
        }
    }

    #[test]
    fn the_echo_is_the_slow_convolutions() {
        let mut dice = Dice(8);
        // Longer than the response, so that the oldest blocks are written over, and with a length that is no whole number of blocks.
        let (sound, response) =
            (sound(&mut dice, 9), (0..3 * BLOCK + 77).map(|at| noise(&mut dice) * (-(at as f32) / 900.0).exp()).collect::<Vec<_>>());
        let parts = spectra(&response);
        assert_eq!(parts.len(), 5);
        let mut convolver = Convolver::new();
        convolver.begin(parts.len());
        let whole = slowly(&sound, &response);
        close(&echo(&mut convolver, &parts, &sound, [1.0; 2]), &whole, 2e-3);
        // Used again, for a shorter response: nothing is left of the first.
        let short = spectra(&response[..1500]);
        convolver.begin(short.len());
        close(&echo(&mut convolver, &short, &sound, [1.0; 2]), &slowly(&sound, &response[..1500]), 2e-3);
    }

    #[test]
    fn many_at_once_are_the_same_to_the_last_bit() {
        let mut dice = Dice(21);
        let all: Vec<Spectrum> = (0..2 * AT_ONCE).map(|_| std::array::from_fn(|_| noise(&mut dice))).collect();
        let some: [_; AT_ONCE] = std::array::from_fn(|i| (&all[2 * i], &all[2 * i + 1]));
        let (mut one, mut many) = ([[0.25; PART]; 2], [[0.25; PART]; 2]);
        // SAFETY: the tests need such a processor, as the game does.
        unsafe {
            some.iter().for_each(|s| add_products(&mut one, std::array::from_ref(s)));
            add_products(&mut many, &some);
        }
        assert!(one.iter().flatten().zip(many.iter().flatten()).all(|(a, b)| a.to_bits() == b.to_bits()));
    }

    /// `cargo test --release -p hustler-sound how_long_a_block_takes -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement"]
    fn how_long_a_block_takes() {
        let mut dice = Dice(5);
        // Twelve rooms with three seconds each, by turns, as in a street: more than the processor keeps near.
        let parts: Vec<Vec<Spectrum>> = (0..12).map(|_| (0..140).map(|_| std::array::from_fn(|_| noise(&mut dice) * 1e-3)).collect()).collect();
        let mut rooms: Vec<Convolver> = (0..12).map(|_| Convolver::new()).collect();
        rooms.iter_mut().for_each(|r| r.begin(140));
        let sound: Vec<f32> = sound(&mut dice, 1);
        let block: &[f32; BLOCK] = sound.first_chunk().unwrap();
        let mut run = |n: usize| {
            let from = std::time::Instant::now();
            for _ in 0..n {
                for (room, parts) in rooms.iter_mut().zip(&parts) {
                    // SAFETY: as above.
                    std::hint::black_box(unsafe { room.block(parts, block, [1.0; 2]) });
                }
            }
            from.elapsed().as_secs_f64() * 1e6 / (12 * n) as f64
        };
        run(150);
        println!("{:.1} us a block", (0..5).map(|_| run(40)).fold(f64::MAX, f64::min));
    }

    #[test]
    fn the_strength_goes_from_one_to_the_other_within_a_block() {
        let mut dice = Dice(9);
        let sound = sound(&mut dice, 1);
        let parts = spectra(&[0.5]);
        let mut convolver = Convolver::new();
        convolver.begin(parts.len());
        let wanted: Vec<f32> = sound.iter().enumerate().map(|(at, x)| x * (0.25 + 0.5 * at as f32 / BLOCK as f32)).collect();
        close(&echo(&mut convolver, &parts, &sound, [0.25, 0.75]), &wanted, 1e-5);
    }

    #[test]
    fn silence_and_what_is_no_number_leave_nothing_behind() {
        let mut dice = Dice(10);
        let parts = spectra(&(0..2 * BLOCK).map(|_| noise(&mut dice)).collect::<Vec<_>>());
        let mut convolver = Convolver::new();
        convolver.begin(parts.len());
        let mut strange = sound(&mut dice, 1);
        strange[7] = f32::NAN;
        strange[8] = f32::INFINITY;
        strange[9] = 1e-30;
        assert!(echo(&mut convolver, &parts, &strange, [1.0; 2]).iter().all(|x| x.is_finite()));
        // As long as the response reaches, and then nothing, not even something small.
        let after = echo(&mut convolver, &parts, &[0.0; 4 * BLOCK], [1.0; 2]);
        assert!(after[..2 * BLOCK].iter().any(|&x| x != 0.0) && after[2 * BLOCK..].iter().all(|&x| x == 0.0));
        // No response at all is no echo.
        convolver.begin(0);
        assert!(echo(&mut convolver, &[], &strange, [1.0; 2]).iter().all(|&x| x == 0.0));
    }
}
