use std::fmt;
use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(because::Error)]
pub(crate) struct Error {
    message: Message,
    source: Option<Box<Source>>,
}

#[derive(because::Message)]
pub(crate) enum Message {
    #[message("{0}")]
    Arguments(clap::Error),
    #[message("missing `CARGO_MANIFEST_DIR`")]
    MissingManifestDir,
    #[message("Missing root directory")]
    MissingRootDirectory,
    #[message("{0}")]
    Path(PathBuf),
    #[message("{from} to {to}")]
    Renaming { from: PathBuf, to: PathBuf },
    #[message("Running {0}")]
    Running(PathBuf),
    #[message("Reading output of {0}")]
    ReadingOutput(PathBuf),
    #[message("Parsing output of {0}")]
    ParsingOutput(PathBuf),
    #[message("missing stdout")]
    MissingStdout,
    #[message("Command failed: {0}")]
    CommandFailed(ExitStatus),
    #[message("Missing tests binary")]
    MissingTestsBinary,
    #[message("Missing comparison binary")]
    MissingComparisonBinary,
    #[message("Sanity check failed")]
    SanityCheck,
    #[message("Collecting size sets")]
    CollectingSizeSets,
    #[message("Reading system information")]
    SystemInformation,
    #[message("Formatting report")]
    Formatting,
    #[message("Missing {0}")]
    MissingFile(PathBuf),
    #[message("Duplicate size set for {framework} in {suite}")]
    DuplicateSizeSet { suite: String, framework: String },
    #[message("{id}: {path}")]
    CopyingPlot { id: String, path: PathBuf },
    #[message("{0} builds failed")]
    BuildsFailed(usize),
    #[message("Bench failed")]
    BenchFailed,
    #[message("Build failed")]
    BuildFailed,
    #[message("Check failed")]
    CheckFailed,
    #[message("Clippy failed")]
    ClippyFailed,
    #[message("Run failed")]
    RunFailed,
}

#[derive(Debug, because::Source)]
enum Source {
    Error(Error),
    Fmt(fmt::Error),
    Io(io::Error),
    Json(serde_json::Error),
    Sysinfo(sysinfo::Error),
    Toml(toml::de::Error),
}

impl From<fmt::Error> for Error {
    #[inline]
    fn from(error: fmt::Error) -> Self {
        Self {
            message: Message::Formatting,
            source: Some(Box::new(Source::Fmt(error))),
        }
    }
}
