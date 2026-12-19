// SPDX-License-Identifier: GPL-3.0-or-later

//! Runs qpdf and Ghostscript.
//!
//! Results are written to a temporary file next to the destination and only
//! moved into place once they are known to be good, so a failure never damages
//! an existing file. Dropping a future kills its process.

use std::{
    ffi::OsStr,
    fmt, fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use gtk::{gio, glib};
use tempfile::NamedTempFile;

use crate::files;

const QPDF: &str = "qpdf";
const GHOSTSCRIPT: &str = "gs";

#[derive(Debug)]
pub enum Error {
    MissingProgram(&'static str),
    PasswordRequired,
    /// The compressed file would not be smaller than the original.
    NotSmaller,
    Failed {
        program: &'static str,
        details: String,
    },
    /// An error in one of several input files.
    InFile {
        name: String,
        error: Box<Error>,
    },
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingProgram(program) => write!(f, "“{program}” is not installed"),
            Self::PasswordRequired => write!(f, "The file is protected with a password"),
            Self::NotSmaller => write!(
                f,
                "The result would not be smaller than the original, so it was not saved. \
                 Try a lower quality."
            ),
            Self::Failed { program, details } if details.is_empty() => {
                write!(f, "{program} could not process the file")
            }
            Self::Failed { details, .. } => write!(f, "{details}"),
            Self::InFile { name, error } => write!(f, "{name}: {error}"),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Quality {
    Screen,
    Ebook,
    Printer,
    Prepress,
}

impl Quality {
    fn setting(self) -> &'static str {
        match self {
            Self::Screen => "-dPDFSETTINGS=/screen",
            Self::Ebook => "-dPDFSETTINGS=/ebook",
            Self::Printer => "-dPDFSETTINGS=/printer",
            Self::Prepress => "-dPDFSETTINGS=/prepress",
        }
    }
}

#[derive(Debug)]
pub struct Sizes {
    pub before: u64,
    pub after: u64,
}

pub async fn compress(input: &Path, output: &Path, quality: Quality) -> Result<Sizes, Error> {
    // Ghostscript exits successfully, producing a blank page, when the input is
    // encrypted or broken. Check the file before and after.
    let pages = page_count(input).await?;

    let result = Output::new(output)?;
    let mut output_file = std::ffi::OsString::from("-sOutputFile=");
    output_file.push(result.name());

    let run = run(
        GHOSTSCRIPT,
        &[
            "-q".as_ref(),
            "-dNOPAUSE".as_ref(),
            "-dBATCH".as_ref(),
            "-sDEVICE=pdfwrite".as_ref(),
            "-sstdout=%stderr".as_ref(),
            quality.setting().as_ref(),
            // Relative to the working directory because "%" has a special
            // meaning in this argument, and the folder name may contain it.
            &output_file,
            input.as_os_str(),
        ],
        Some(&result.folder),
    )
    .await?;

    if run.status != 0
        || run.stderr.contains("Couldn't initialise file")
        || page_count(result.file.path()).await? != pages
    {
        return Err(Error::Failed {
            program: GHOSTSCRIPT,
            details: String::new(),
        });
    }

    let sizes = Sizes {
        before: fs::metadata(input)?.len(),
        after: fs::metadata(result.file.path())?.len(),
    };
    if sizes.after >= sizes.before {
        return Err(Error::NotSmaller);
    }

    result.save()?;
    Ok(sizes)
}

/// Joins the files in order and returns the number of pages of the result.
pub async fn merge(inputs: &[PathBuf], output: &Path) -> Result<u32, Error> {
    let mut pages = 0;
    for input in inputs {
        // Checked one by one to tell which file has the problem.
        pages += page_count(input).await.map_err(|error| Error::InFile {
            name: files::name(input),
            error: Box::new(error),
        })?;
    }

    let result = Output::new(output)?;
    let mut args: Vec<&OsStr> = vec!["--empty".as_ref(), "--pages".as_ref()];
    args.extend(inputs.iter().map(|input| input.as_os_str()));
    args.extend(["--".as_ref(), result.file.path().as_os_str()]);
    let run = run(QPDF, &args, None).await?;

    if !matches!(run.status, 0 | 3) || page_count(result.file.path()).await? != pages {
        return Err(Error::Failed {
            program: QPDF,
            details: String::new(),
        });
    }

    result.save()?;
    Ok(pages)
}

async fn page_count(file: &Path) -> Result<u32, Error> {
    let run = run(QPDF, &["--show-npages".as_ref(), file.as_os_str()], None).await?;

    // 3 means that qpdf found problems but could recover from them.
    if !matches!(run.status, 0 | 3) {
        if run.stderr.contains("invalid password") {
            return Err(Error::PasswordRequired);
        }
        return Err(Error::Failed {
            program: QPDF,
            details: "The file is damaged or is not a PDF".into(),
        });
    }

    run.stdout.trim().parse().map_err(|_| Error::Failed {
        program: QPDF,
        details: String::new(),
    })
}

struct Run {
    status: i32,
    stdout: String,
    stderr: String,
}

/// Runs a program to completion. A non-zero status is not an error here.
async fn run(program: &'static str, args: &[&OsStr], folder: Option<&Path>) -> Result<Run, Error> {
    if glib::find_program_in_path(program).is_none() {
        return Err(Error::MissingProgram(program));
    }

    let launcher = gio::SubprocessLauncher::new(
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_PIPE,
    );
    if let Some(folder) = folder {
        launcher.set_cwd(folder);
    }

    let mut argv = vec![OsStr::new(program)];
    argv.extend(args);

    let process = launcher
        .spawn(&argv)
        .map_err(|error| failed(program, &error))?;
    let process = KillOnDrop(process);

    let (stdout, stderr) = process
        .0
        .communicate_future(None)
        .await
        .map_err(|error| failed(program, &error))?;

    let text = |bytes: Option<glib::Bytes>| {
        String::from_utf8_lossy(bytes.as_deref().unwrap_or_default()).into_owned()
    };
    let run = Run {
        // -1 when a signal ended the process.
        status: if process.0.has_exited() {
            process.0.exit_status()
        } else {
            -1
        },
        stdout: text(stdout),
        stderr: text(stderr),
    };
    if !run.stderr.is_empty() {
        eprintln!("{program} (status {}): {}", run.status, run.stderr.trim());
    }
    Ok(run)
}

fn failed(program: &'static str, error: &glib::Error) -> Error {
    Error::Failed {
        program,
        details: error.message().to_owned(),
    }
}

struct KillOnDrop(gio::Subprocess);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        // Does nothing if the process has already finished.
        self.0.force_exit();
    }
}

/// A temporary file that replaces the destination when saved and is deleted
/// otherwise.
struct Output {
    file: NamedTempFile,
    folder: PathBuf,
    destination: PathBuf,
}

impl Output {
    fn new(destination: &Path) -> io::Result<Self> {
        // Write through symbolic links instead of replacing them.
        let destination = fs::canonicalize(destination).unwrap_or_else(|_| destination.into());
        let folder = destination
            .parent()
            .ok_or(io::ErrorKind::InvalidInput)?
            .to_path_buf();

        // Keep the permissions of a replaced file; the umask applies to new ones.
        let existing = fs::metadata(&destination)
            .ok()
            .map(|data| data.permissions());
        let file = tempfile::Builder::new()
            .prefix(".archivista-")
            .suffix(".pdf")
            .permissions(fs::Permissions::from_mode(0o666))
            .tempfile_in(&folder)?;
        if let Some(permissions) = existing {
            file.as_file().set_permissions(permissions)?;
        }

        Ok(Self {
            file,
            folder,
            destination,
        })
    }

    fn name(&self) -> &OsStr {
        self.file.path().file_name().unwrap_or_default()
    }

    fn save(self) -> io::Result<()> {
        self.file.persist(&self.destination)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// Each test gets its own main context, as they run in parallel.
    fn wait<T>(future: impl Future<Output = T>) -> T {
        let context = glib::MainContext::new();
        context
            .with_thread_default(|| context.block_on(future))
            .unwrap()
    }

    /// A PDF with uncompressed content, so that there is something to reduce.
    fn sample(path: &Path, pages: u32) {
        let folder = path.parent().unwrap();
        let status = Command::new(GHOSTSCRIPT)
            .current_dir(folder)
            .args(["-q", "-dBATCH", "-dNOPAUSE", "-sDEVICE=pdfwrite"])
            .args(["-dCompressPages=false", "-sOutputFile=sample.tmp", "-c"])
            .arg(format!(
                "1 1 {pages} {{pop 0 1 2000 {{dup 500 mod exch 700 mod moveto 9 9 rlineto stroke}} for showpage}} for"
            ))
            .status()
            .unwrap();
        assert!(status.success());
        fs::rename(folder.join("sample.tmp"), path).unwrap();
    }

    fn entries(folder: &Path) -> usize {
        fs::read_dir(folder).unwrap().count()
    }

    #[test]
    fn compresses_with_unusual_names() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("100% *raro* %d");
        fs::create_dir(&folder).unwrap();
        let (input, output) = (folder.join("a %d & ñ.pdf"), folder.join("-b %d.pdf"));
        sample(&input, 3);

        let sizes = wait(compress(&input, &output, Quality::Ebook)).unwrap();

        assert!(sizes.after < sizes.before);
        assert_eq!(fs::metadata(&output).unwrap().len(), sizes.after);
        assert_eq!(wait(page_count(&output)).unwrap(), 3);
        assert_eq!(entries(&folder), 2);
    }

    #[test]
    fn replaces_the_input_and_keeps_its_permissions() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.pdf");
        sample(&file, 2);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();

        wait(compress(&file, &file, Quality::Screen)).unwrap();

        assert_eq!(wait(page_count(&file)).unwrap(), 2);
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
        assert_eq!(entries(folder.path()), 1);
    }

    #[test]
    fn failures_leave_the_destination_untouched() {
        let folder = tempfile::tempdir().unwrap();
        let (input, output) = (folder.path().join("a.pdf"), folder.path().join("b.pdf"));
        fs::write(&input, "not a pdf").unwrap();
        fs::write(&output, "precious").unwrap();

        let error = wait(compress(&input, &output, Quality::Ebook)).unwrap_err();

        assert!(matches!(error, Error::Failed { program: QPDF, .. }));
        assert_eq!(fs::read_to_string(&output).unwrap(), "precious");
        assert_eq!(entries(folder.path()), 2);
    }

    #[test]
    fn detects_passwords() {
        let folder = tempfile::tempdir().unwrap();
        let (plain, locked) = (folder.path().join("a.pdf"), folder.path().join("b.pdf"));
        sample(&plain, 1);
        let status = Command::new(QPDF)
            .args(["--encrypt", "--user-password=x", "--owner-password=y"])
            .args(["--bits=256", "--"])
            .args([&plain, &locked])
            .status()
            .unwrap();
        assert!(status.success());

        let output = folder.path().join("c.pdf");
        let error = wait(compress(&locked, &output, Quality::Ebook)).unwrap_err();

        assert!(matches!(error, Error::PasswordRequired));
        assert!(!output.exists());
    }

    #[test]
    fn does_not_save_a_larger_file() {
        let folder = tempfile::tempdir().unwrap();
        let (input, once) = (folder.path().join("a.pdf"), folder.path().join("b.pdf"));
        let twice = folder.path().join("c.pdf");
        sample(&input, 1);
        wait(compress(&input, &once, Quality::Ebook)).unwrap();
        // Object streams make it smaller than anything Ghostscript writes.
        let status = Command::new(QPDF)
            .args(["--object-streams=generate", "--recompress-flate"])
            .args(["--compression-level=9", "--replace-input"])
            .arg(&once)
            .status()
            .unwrap();
        assert!(status.success());

        let error = wait(compress(&once, &twice, Quality::Ebook)).unwrap_err();

        assert!(matches!(error, Error::NotSmaller));
        assert!(!twice.exists());
    }

    /// Text of each page, to check their order.
    fn text(path: &Path) -> String {
        let output = Command::new(GHOSTSCRIPT)
            .args(["-q", "-dBATCH", "-dNOPAUSE", "-sDEVICE=txtwrite"])
            .args(["-sOutputFile=-".as_ref(), path.as_os_str()])
            .output()
            .unwrap();
        String::from_utf8(output.stdout)
            .unwrap()
            .split_whitespace()
            .collect()
    }

    fn lettered(path: &Path, letter: char) {
        let folder = path.parent().unwrap();
        let status = Command::new(GHOSTSCRIPT)
            .current_dir(folder)
            .args(["-q", "-dBATCH", "-dNOPAUSE", "-sDEVICE=pdfwrite"])
            .args(["-sOutputFile=lettered.tmp", "-c"])
            .arg(format!(
                "/Helvetica findfont 20 scalefont setfont 1 1 2 {{72 700 moveto ({letter}) show 9 string cvs show showpage}} for"
            ))
            .status()
            .unwrap();
        assert!(status.success());
        fs::rename(folder.join("lettered.tmp"), path).unwrap();
    }

    #[test]
    fn merges_in_order_even_over_an_input() {
        let folder = tempfile::tempdir().unwrap();
        let (a, b) = (
            folder.path().join("a 1-2.pdf"),
            folder.path().join("ñ %d.pdf"),
        );
        lettered(&a, 'A');
        lettered(&b, 'B');

        let inputs = [b.clone(), a.clone(), b.clone()];
        assert_eq!(wait(merge(&inputs, &a)).unwrap(), 6);

        assert_eq!(text(&a), "B1B2A1A2B1B2");
        assert_eq!(entries(folder.path()), 2);
    }

    #[test]
    fn merge_names_the_file_with_the_problem() {
        let folder = tempfile::tempdir().unwrap();
        let (good, bad) = (folder.path().join("a.pdf"), folder.path().join("bad.pdf"));
        let output = folder.path().join("c.pdf");
        sample(&good, 1);
        fs::write(&bad, "not a pdf").unwrap();

        let error = wait(merge(&[good, bad], &output)).unwrap_err();

        assert!(error.to_string().starts_with("bad.pdf: "), "{error}");
        assert!(!output.exists());
    }

    #[test]
    fn reports_missing_programs() {
        let result = wait(run("archivista-no-such-program", &[], None));
        assert!(matches!(result, Err(Error::MissingProgram(_))));
    }

    #[test]
    fn aborting_the_task_kills_the_process() {
        let folder = tempfile::tempdir().unwrap();
        let (started, finished) = (folder.path().join("a"), folder.path().join("b"));
        let script = format!(
            "touch '{}'; sleep 1; touch '{}'",
            started.display(),
            finished.display()
        );
        wait(async {
            // The same way the Cancel button does it.
            let task = glib::MainContext::ref_thread_default().spawn_local(async move {
                let _ = run("sh", &["-c".as_ref(), script.as_ref()], None).await;
            });
            glib::timeout_future(std::time::Duration::from_millis(300)).await;
            task.abort();
        });
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert!(started.exists());
        assert!(!finished.exists());
    }
}
