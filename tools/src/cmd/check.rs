use std::ffi::OsString;
use std::path::Path;

use because::Context;
use clap::Parser;

use crate::bins::BinArgs;
use crate::error::{Message, Result};
use crate::tests;
use crate::{Manifest, SharedArgs};

#[derive(Parser)]
pub(crate) struct Args {
    #[command(flatten)]
    shared: SharedArgs,
    #[command(flatten)]
    bin: BinArgs,
    remaining: Vec<OsString>,
}

pub(crate) fn entry(a: &Args, manifest: &Manifest, target: &Path, output: &Path) -> Result<()> {
    let bins = manifest.bins(target, output, &a.shared, &a.bin)?;

    for b in &bins {
        println!("{}: Sanity checking", b.report.id);

        b.tests()?
            .run(&["--iter", "1"], &[])
            .context(Message::SanityCheck)?;

        b.comparison()?.run(&[], &[])?;
    }

    let mut ok = true;

    for report in manifest.reports(&a.shared) {
        let build = tests::build(report, "build", [], &a.remaining[..], true)?;
        ok |= build.report();
    }

    if !ok {
        return Err(Message::CheckFailed.into());
    }

    Ok(())
}
