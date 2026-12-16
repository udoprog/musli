use std::ffi::OsString;

use because::Context;
use clap::Parser;

use crate::error::{Message, Result};
use crate::{Manifest, SharedArgs, command};

#[derive(Parser)]
pub(crate) struct Args {
    #[command(flatten)]
    shared: SharedArgs,
    remaining: Vec<OsString>,
}

pub(crate) fn entry(args: &Args, manifest: &Manifest) -> Result<()> {
    let mut ok = true;

    for report in manifest.reports(&args.shared) {
        let mut child = command::cargo(report, "bench", None::<OsString>, &args.remaining[..])?;
        command::print(&child);
        ok &= child
            .status()
            .with_context(|| Message::Running("cargo".into()))?
            .success();
    }

    if !ok {
        return Err(Message::BenchFailed.into());
    }

    Ok(())
}
