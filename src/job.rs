//! Zajistí, že spuštěný program skončí spolu s Lunou, i když Lunu někdo zabije.

use std::{
    io,
    os::windows::io::{AsRawHandle, BorrowedHandle},
    ptr::null,
};

use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    },
};

pub struct Job(HANDLE);

// SAFETY: handle úlohy není vázaný na vlákno a kromě zavření se s ním nic nedělá.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    pub fn with(child: BorrowedHandle) -> io::Result<Self> {
        // SAFETY: handle se kontroluje a struktura má správnou velikost.
        unsafe {
            let job = Self(CreateJobObjectW(null(), null()));
            if job.0.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let set = SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            );
            if set == 0 || AssignProcessToJobObject(job.0, child.as_raw_handle()) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: handle patří jen této struktuře.
        unsafe { CloseHandle(self.0) };
    }
}
