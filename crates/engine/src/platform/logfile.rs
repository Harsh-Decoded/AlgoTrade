//! One log file per IST day, `app.2026-12-14.log`, opened when the day's first line is written. Adapted from the
//! PrimeRMS daily-file writer without its pruning: nothing is deleted until the retention period is decided
//! (addendum D.6, decision 0010). [`read`] reads the files back for the App log tab and the Live log.

pub mod read;

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use jiff::civil::Date;

use crate::clock::market_time_zone;

#[derive(Debug)]
pub(crate) struct IstDailyFile {
    dir: PathBuf,
    stem: &'static str,
    open: Option<(Date, File)>,
}

impl IstDailyFile {
    pub(crate) fn new(dir: &Path, stem: &'static str) -> Self {
        Self { dir: dir.to_path_buf(), stem, open: None }
    }

    /// The file for the IST day that `at` falls in.
    pub(crate) fn path_at(dir: &Path, stem: &str, at: Timestamp) -> PathBuf {
        let day = at.to_zoned_datetime(market_time_zone()).date();
        dir.join(format!("{stem}.{day}.log"))
    }

    fn file_for_now(&mut self) -> io::Result<&mut File> {
        let now = Timestamp::now();
        let today = now.to_zoned_datetime(market_time_zone()).date();
        if !matches!(&self.open, Some((day, _)) if *day == today) {
            self.open = None;
            let file = OpenOptions::new().create(true).append(true).open(Self::path_at(&self.dir, self.stem, now))?;
            self.open = Some((today, file));
        }
        Ok(&mut self.open.as_mut().expect("opened just above").1)
    }
}

impl Write for IstDailyFile {
    fn write(&mut self, line: &[u8]) -> io::Result<usize> {
        let result = self.file_for_now()?.write(line);
        if result.is_err() {
            // Open the file again with the next line: the folder may have come back.
            self.open = None;
        }
        result
    }

    fn flush(&mut self) -> io::Result<()> {
        match &mut self.open {
            Some((_, file)) => file.flush(),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_file_after_the_ist_day() {
        let dir = Path::new("logs");
        // 18:29:59 UTC is 23:59:59 IST on the 14th; one second later it is the 15th in IST.
        let before = "2026-12-14T18:29:59Z".parse().unwrap();
        let after = "2026-12-14T18:30:00Z".parse().unwrap();
        assert_eq!(IstDailyFile::path_at(dir, "app", before), dir.join("app.2026-12-14.log"));
        assert_eq!(IstDailyFile::path_at(dir, "app", after), dir.join("app.2026-12-15.log"));
    }
}
