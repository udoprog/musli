use std::ffi::OsString;

use clap::Parser;

use crate::error::{Message, Result};
use crate::{Manifest, SharedArgs, tests};

#[derive(Parser)]
pub(crate) struct Args {
    #[command(flatten)]
    shared: SharedArgs,
    remaining: Vec<OsString>,
}

pub(crate) fn entry(args: &Args, manifest: &Manifest) -> Result<()> {
    let mut ok = true;

    for report in manifest.reports(&args.shared) {
        let build = tests::build(report, "build", [], &args.remaining[..], true)?;
        ok &= build.report();
    }

    if !ok {
        return Err(Message::BuildFailed.into());
    }

    Ok(())
}
