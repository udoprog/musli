#![no_std]

extern crate std;

extern crate alloc;

use std::env;
use std::fmt;
use std::format;
use std::fs;
use std::hint::black_box;
use std::io::{StdoutLock, Write};
use std::mem::align_of;
use std::mem::{replace, take};
use std::path::PathBuf;
use std::prelude::v1::*;
use std::time::Instant;

use anyhow::{Context as _, Result, bail};
use tests::AlignedBuf;
use tests::Generate;
use tests::models::*;
use tests::utils;

const ALIGNMENT: usize = align_of::<u128>();

struct SizeSet {
    framework: &'static str,
    suite: &'static str,
    samples: Vec<i64>,
}

tests::options! {
    pub unsafe fn init_constants();
    pub(crate) fn enumerate_constants();
    static ITER: usize = 1000, 2;
    static LARGE: usize = 10, 2;
    static PRIMITIVES: usize = 500, 2;
    static PACKED: usize = 500, 2;
    static FULL_ENUM: usize = 500, 2;
    static ALLOCATED: usize = 100, 2;
    static MESHES: usize = 10, 2;
}

struct Ctxt<'a> {
    o: &'a mut StdoutLock<'static>,
    target: PathBuf,
    iter: usize,
    random: bool,
    all: bool,
    size: bool,
    filter: Vec<String>,
    seed: u64,
    alignment: usize,
    verbose: bool,
    save: bool,
    decode: Vec<(String, PathBuf)>,
    failures: usize,
}

struct StepInfo<'a> {
    name: &'a str,
    framework: &'a str,
    suite: &'a str,
    n: usize,
    index: usize,
}

impl Ctxt<'_> {
    fn condition(&self, name: &str) -> bool {
        if self.filter.is_empty() {
            return true;
        }

        self.filter.iter().all(|f| name.contains(f))
    }

    #[inline(never)]
    fn save_file(&mut self, bytes: &[u8], name: fmt::Arguments<'_>) -> Result<PathBuf> {
        let path = self.target.join(format!("{name}.bin"));

        if self.verbose {
            writeln!(self.o, "Saving: {}", path.display())?;
        }

        if let Some(dir) = path.parent()
            && !dir.is_dir()
        {
            fs::create_dir_all(dir).with_context(|| path.display().to_string())?;
        }

        fs::write(&path, bytes).with_context(|| path.display().to_string())?;
        Ok(path)
    }

    #[inline(never)]
    fn write_bytes(
        &mut self,
        info: &StepInfo<'_>,
        bytes: Option<&[u8]>,
        suffix: &str,
    ) -> Result<()> {
        if let Some(bytes) = bytes {
            let path = self.save_file(
                bytes,
                format_args!(
                    "{}_{}_{}_{}_{suffix}",
                    info.framework, info.suite, info.n, info.index
                ),
            )?;
            writeln!(
                self,
                "{}: failing structure written to {}",
                info.index,
                path.display()
            )?;
        }

        Ok(())
    }

    #[inline(never)]
    fn begin_run(&mut self, name: &str) -> Result<Option<(Instant, usize)>> {
        if !self.condition(name) {
            return Ok(None);
        }

        write!(self, "{name}: ")?;
        self.flush()?;
        Ok(Some((Instant::now(), self.iter / 10)))
    }

    #[inline(never)]
    fn tick_run(&mut self, n: usize, step: usize) -> Result<()> {
        if step == 0 || n.is_multiple_of(step) {
            write!(self, ".")?;
            self.flush()?;
        }

        Ok(())
    }

    #[inline(never)]
    fn end_run(&mut self, start: Instant) -> Result<()> {
        let duration = Instant::now().duration_since(start);
        writeln!(self, " {duration:?}")?;
        Ok(())
    }

    #[inline(never)]
    fn fail_setup(&mut self, error: &dyn fmt::Display) -> Result<()> {
        self.failures += 1;
        writeln!(self, "E")?;
        writeln!(self)?;
        writeln!(self, "error during setup: {error}")?;
        Ok(())
    }

    #[inline(never)]
    fn fail_step(
        &mut self,
        info: &StepInfo<'_>,
        stage: &str,
        error: &dyn fmt::Display,
        bytes: Option<&[u8]>,
    ) -> Result<()> {
        self.failures += 1;
        write!(self, "E")?;
        writeln!(self)?;
        writeln!(self, "{}: error during {stage}: {error}", info.index)?;

        if let Some(bytes) = bytes {
            self.write_bytes(info, Some(bytes), "error")?;
        }

        Ok(())
    }

    #[inline(never)]
    fn report_mismatch(
        &mut self,
        info: &StepInfo<'_>,
        actual: &dyn fmt::Debug,
        expected: &dyn fmt::Debug,
        bytes: Option<&[u8]>,
        is_inexact: bool,
        mismatch: &mut bool,
    ) -> Result<bool> {
        if is_inexact {
            // Only show the first one, and keep looking for errors.
            if replace(mismatch, true) {
                return Ok(true);
            }
        } else {
            self.failures += 1;
        }

        write!(self, "C")?;
        writeln!(self)?;
        writeln!(
            self,
            "{}: model mismatch: {} struct {}",
            info.name, info.suite, info.index
        )?;
        writeln!(self, "  Actual: {actual:?}")?;
        writeln!(self, "Expected: {expected:?}")?;
        self.write_bytes(info, bytes, "error")?;

        if is_inexact {
            writeln!(
                self,
                "{}: this is not a failure, since the framework is known to be inexact",
                info.name
            )?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    #[inline(never)]
    fn report_size_error(
        &mut self,
        name: &str,
        stage: &str,
        error: &dyn fmt::Display,
    ) -> Result<()> {
        writeln!(self, "{name}: error during {stage}: {error}")?;
        Ok(())
    }

    #[inline(never)]
    fn report_decode(&mut self, result: Result<&dyn fmt::Debug, &dyn fmt::Display>) -> Result<()> {
        match result {
            Ok(value) => writeln!(self, "{value:?}")?,
            Err(error) => writeln!(self, "error during decode: {error}")?,
        }

        Ok(())
    }
}

impl Write for Ctxt<'_> {
    #[inline]
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.o.write(buf)
    }

    #[inline]
    fn flush(&mut self) -> std::io::Result<()> {
        self.o.flush()
    }
}

#[inline(never)]
fn run_random(
    cx: &mut Ctxt<'_>,
    name: &str,
    framework: &str,
    suite: &str,
    random_bytes: &[AlignedBuf],
    decode: fn(&[u8]) -> Result<(), String>,
) -> Result<()> {
    if !cx.condition(name) {
        return Ok(());
    }

    write!(cx, "{name}: ")?;
    cx.flush()?;
    let start = Instant::now();

    let step = random_bytes.len() / 10;
    let mut errors = Vec::new();

    for (n, bytes) in random_bytes.iter().enumerate() {
        if step == 0 || n.is_multiple_of(step) {
            if !errors.is_empty() {
                write!(cx, "E")?;
            } else {
                write!(cx, ".")?;
            }

            if cx.verbose {
                for error in errors.drain(..) {
                    writeln!(cx)?;
                    writeln!(cx, "{error}")?;
                    // errors are expected, so don't log them as failures.
                    black_box(error);
                }
            } else {
                // errors are expected, so don't log them as failures.
                black_box(take(&mut errors));
            }

            cx.flush()?;
        }

        if cx.save {
            cx.save_file(
                bytes.as_slice(),
                format_args!("{framework}_{suite}_{n}_decode"),
            )?;
        }

        if let Err(error) = decode(bytes.as_slice()) {
            errors.push(error);
        }
    }

    let duration = Instant::now().duration_since(start);
    writeln!(cx, " {duration:?}")?;
    Ok(())
}

#[inline(never)]
fn run_size(
    cx: &mut Ctxt<'_>,
    name: &str,
    framework: &'static str,
    suite: &'static str,
    out: &mut Vec<SizeSet>,
    next_sample: &mut dyn FnMut() -> Option<Result<usize, (&'static str, String)>>,
) -> Result<()> {
    let mut set = SizeSet {
        framework,
        suite,
        samples: Vec::new(),
    };

    while let Some(res) = next_sample() {
        match res {
            Ok(len) => set.samples.push(len as i64),
            Err((stage, error)) => cx.report_size_error(name, stage, &error)?,
        }
    }

    out.push(set);
    Ok(())
}

#[inline(never)]
fn generate_random_bytes(cx: &Ctxt<'_>) -> Vec<AlignedBuf> {
    let mut random_bytes = Vec::new();
    random_bytes.push(AlignedBuf::new(cx.alignment));

    let mut rng = tests::rng_with_seed(cx.seed);

    for _ in 0..cx.iter {
        let mut alignable = AlignedBuf::new(cx.alignment);
        let bytes: Vec<u8> = Generate::generate_range(&mut rng, 0..256);
        alignable.extend_from_slice(&bytes);
        random_bytes.push(alignable);
    }

    random_bytes
}

fn main() -> Result<()> {
    // SAFETY: These are only initialized *once* at the beginning of the program.
    unsafe {
        init_constants();
        tests::init_statics();
    }

    let target = env::var_os("CARGO_TARGET_DIR")
        .map(|path| PathBuf::from(path).join("musli"))
        .unwrap_or_else(|| PathBuf::from("target").join("musli"));

    let mut it = std::env::args().skip(1);

    let stdout = std::io::stdout();
    let mut _stdout = stdout.lock();

    let mut cx = Ctxt {
        o: &mut _stdout,
        target,
        iter: ITER.get(),
        random: false,
        all: false,
        size: false,
        filter: Vec::new(),
        seed: tests::RNG_SEED,
        alignment: ALIGNMENT,
        verbose: false,
        save: false,
        decode: Vec::new(),
        failures: 0,
    };

    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--iter" => {
                cx.iter = it
                    .next()
                    .context("missing argument for `--iter`")?
                    .parse()
                    .context("bad argument to --iter")?;
            }
            "--seed" => {
                cx.seed = it
                    .next()
                    .context("missing argument for `--seed`")?
                    .parse()
                    .context("bad argument to --seed")?;
            }
            "--align" => {
                cx.alignment = it
                    .next()
                    .context("missing argument for `--align`")?
                    .parse()
                    .context("bad argument to --align")?;
            }
            "--random" => {
                cx.random = true;
            }
            "--all" => {
                cx.all = true;
            }
            "--size" => {
                cx.size = true;
            }
            "--decode" => {
                let id = it
                    .next()
                    .context("missing `id` argument for `--decode <id> <path>`")?;

                let path = it
                    .next()
                    .context("missing `path` argument for `--decode <id> <path>`")?;

                cx.decode.push((id.to_owned(), PathBuf::from(path)));
            }
            "--verbose" => {
                cx.verbose = true;
            }
            "--save" => {
                cx.save = true;
            }
            "-h" | "--help" => {
                writeln!(cx, "Available options:")?;
                writeln!(
                    cx,
                    " --iter <count>  - Run the given number of iterations (default: {})",
                    ITER.get()
                )?;
                writeln!(
                    cx,
                    " --random        - Feed each framework randomly generated."
                )?;
                writeln!(
                    cx,
                    " --size          - Construct random data structures and print their sizes."
                )?;
                writeln!(
                    cx,
                    " --seed <seed>   - Use the specified random seed (default: {}).",
                    tests::RNG_SEED
                )?;
                writeln!(
                    cx,
                    " --align <align> - Use the specified random seed (default: {ALIGNMENT})."
                )?;
                writeln!(
                    cx,
                    " --save          - Before decoding something, save the bytes to the `target` folder. Use `--verbose` to figure out where."
                )?;
                writeln!(cx)?;
                writeln!(
                    cx,
                    "Variables in use that can be overrided through environment variables, note that running under miri reduces their value:"
                )?;
                writeln!(cx)?;

                enumerate_constants(|key, value| writeln!(cx, "  {key} = {value:?}"))?;
                tests::enumerate_statics(|key, value| writeln!(cx, "  {key} = {value:?}"))?;
                return Ok(());
            }
            other if other.starts_with("--") => {
                bail!("Bad argument: {other}");
            }
            _ => {
                cx.filter.push(arg);
            }
        }
    }

    macro_rules! random {
        // musli value is not a bytes-oriented encoding.
        (musli_value $($tt:tt)*) => {};

        ($framework:ident, $name:ident, $cx:ident, $random_bytes:ident, $ty:ty, $size_hint:expr) => {{
            tests::if_supported! {
                $framework, $name, {
                    if utils::$framework::is_enabled() {
                        run_random(
                            $cx,
                            concat!(stringify!($framework), "/", stringify!($name), "/random"),
                            stringify!($framework),
                            stringify!($name),
                            $random_bytes,
                            |bytes| match utils::$framework::decode::<$ty>(bytes) {
                                Ok(value) => {
                                    black_box(value);
                                    Ok(())
                                }
                                Err(error) => Err(format!("{error}")),
                            },
                        )?;
                    }
                }
            }
        }};
    }

    macro_rules! size {
        // musli value is not a bytes-oriented encoding.
        (musli_value $($tt:tt)*) => {};

        ($framework:ident, $values:ident, $name:ident, $cx:ident, $ty:ty, $size_hint:expr, $out:ident) => {{
            tests::if_supported! {
                $framework, $name, {
                    let name = concat!(stringify!($framework), "/", stringify!($name), "/size");

                    if utils::$framework::is_enabled() && $cx.condition(name) {
                        match utils::$framework::setup() {
                            Ok(mut buf) => {
                                let mut it = $values.iter();
                                run_size(
                                    $cx,
                                    name,
                                    stringify!($framework),
                                    stringify!($name),
                                    $out,
                                    &mut || {
                                        let var = it.next()?;
                                        let mut state = buf.state();

                                        if let Err(error) = state.reset($size_hint, var) {
                                            return Some(Err(("reset", format!("{error}"))));
                                        }

                                        Some(match state.encode(var) {
                                            Ok(value) => Ok(value.len()),
                                            Err(error) => Err(("encode", format!("{error}"))),
                                        })
                                    },
                                )?;
                            }
                            Err(error) => {
                                $cx.report_size_error(name, "setup", &error)?;
                            }
                        }
                    }
                }
            }
        }};
    }

    macro_rules! run {
        ($framework:ident, $values:ident, $name:ident, $cx:ident, $ty:ty, $size_hint:expr, $compare:path) => {{
            tests::if_supported! {
                $framework, $name, {
                    let name = concat!(stringify!($framework), "/", stringify!($name));

                    if utils::$framework::is_enabled()
                        && let Some((start, step)) = $cx.begin_run(name)?
                    {
                        let mut buf = match utils::$framework::setup() {
                            Ok(buf) => buf,
                            Err(error) => {
                                $cx.fail_setup(&error)?;
                                return Ok(());
                            }
                        };

                        let is_inexact = tests::is_inexact(stringify!($framework));
                        let mut mismatch = false;

                        'outer: for n in 0..$cx.iter {
                            $cx.tick_run(n, step)?;

                            for (index, var) in $values.iter().enumerate() {
                                let info = StepInfo {
                                    name,
                                    framework: stringify!($framework),
                                    suite: stringify!($name),
                                    n,
                                    index,
                                };
                                let mut state = buf.state();

                                if let Err(error) = state.reset($size_hint, var) {
                                    $cx.fail_step(&info, "reset", &error, None)?;
                                    break 'outer;
                                }

                                let mut out = match state.encode(var) {
                                    Ok(value) => value,
                                    Err(error) => {
                                        $cx.fail_step(&info, "encode", &error, None)?;
                                        break 'outer;
                                    }
                                };

                                if $cx.save {
                                    $cx.write_bytes(&info, out.as_bytes(), "decode")?;
                                }

                                let actual = match out.decode::<$ty>() {
                                    Ok(value) => value,
                                    Err(error) => {
                                        $cx.fail_step(&info, "decode", &error, out.as_bytes())?;
                                        break 'outer;
                                    }
                                };

                                if !$compare(&actual, var)
                                    && !$cx.report_mismatch(
                                        &info,
                                        &actual,
                                        var,
                                        out.as_bytes(),
                                        is_inexact,
                                        &mut mismatch,
                                    )?
                                {
                                    break 'outer;
                                }
                            }
                        }

                        $cx.end_run(start)?;
                    }
                }
            }
        }};
    }

    let mut rng = tests::rng_with_seed(cx.seed);

    let mut size_sets = Vec::<SizeSet>::new();
    let other = !cx.random && !cx.size && !cx.all && cx.decode.is_empty();

    macro_rules! build {
        ($name:ident, $ty:ty, $num:expr, $size_hint:expr) => {{
            if cx.random {
                let random_bytes = generate_random_bytes(&cx);

                fn $name(cx: &mut Ctxt<'_>, random_bytes: &[AlignedBuf]) -> Result<()> {
                    tests::feature_matrix!(random, $name, cx, random_bytes, $ty, $size_hint);
                    Ok(())
                }

                $name(&mut cx, &random_bytes[..])?;
            }

            if cx.size || other {
                let values = rng.next_vector::<$ty>($num.get());

                if cx.size {
                    fn $name(
                        cx: &mut Ctxt<'_>,
                        values: &[$ty],
                        out: &mut Vec<SizeSet>,
                    ) -> Result<()> {
                        tests::feature_matrix!(size, values, $name, cx, $ty, $size_hint, out);
                        Ok(())
                    }

                    $name(&mut cx, &values[..], &mut size_sets)?;
                }

                if other {
                    fn $name(cx: &mut Ctxt<'_>, values: &[$ty]) -> Result<()> {
                        tests::feature_matrix!(
                            run,
                            values,
                            $name,
                            cx,
                            $ty,
                            $size_hint,
                            tests::partial_eq
                        );
                        Ok(())
                    }

                    $name(&mut cx, &values[..])?;
                }
            }
        }};
    }

    tests::types!(build);

    if cx.all {
        macro_rules! all {
            ($name:ident, $ty:ty, $compare:path) => {
                fn $name(cx: &mut Ctxt<'_>) -> Result<()> {
                    let mut rng = tests::rng_with_seed(cx.seed);

                    let values: Vec<$ty> = rng.next_vector::<$ty>(ITER.get());
                    tests::feature_matrix!(run, values, $name, cx, $ty, 0, $compare);
                    Ok(())
                }

                $name(&mut cx)?;
            };
        }

        tests::basic_types!(all);
    }

    for (what, path) in take(&mut cx.decode) {
        let contents = fs::read(&path).with_context(|| format!("{}", path.display()))?;

        macro_rules! decode_inner {
            ($ident:ident, $ty:ty, $compare:path, $framework:ident, $cx:ident, $what:ident, $contents:ident) => {
                tests::if_supported! {
                    $framework, $ident, {
                        if stringify!($ident) == $what {
                            match utils::$framework::decode::<$ty>($contents) {
                                Ok(value) => $cx.report_decode(Ok(&value))?,
                                Err(error) => $cx.report_decode(Err(&error))?,
                            }
                        }
                    }
                }
            };
        }

        macro_rules! decode {
            ($framework:ident) => {
                tests::if_supported! {
                    $framework, decode_bytes, {
                        fn $framework(cx: &mut Ctxt<'_>, what: &str, contents: &[u8]) -> Result<()> {
                            if utils::$framework::is_enabled() && cx.condition(stringify!($framework)) {
                                tests::basic_types!(decode_inner, $framework, cx, what, contents);
                            }

                            Ok(())
                        }

                        $framework(&mut cx, what.as_str(), contents.as_slice())?;
                    }
                }
            };
        }

        tests::feature_matrix!(decode);
    }

    if !size_sets.is_empty() {
        for SizeSet {
            suite,
            framework,
            samples,
        } in size_sets
        {
            writeln!(
                cx,
                "{{\"suite\":\"{suite}\",\"framework\":\"{framework}\",\"samples\":{samples:?}}}"
            )?;
        }
    }

    if cx.failures > 0 {
        bail!("{} round trips failed", cx.failures);
    }

    Ok(())
}
