//! Native Windows crash logging for the editor.
//!
//! Rust panics already reach `editor-crash.log` through the panic hook. This
//! module covers unhandled native exceptions (access violations, callback
//! exceptions, stack overflow): exception code, module+offset of the faulting
//! instruction, access kind/target, thread, symbolized stack when the PDB is
//! next to the executable, recent editor breadcrumbs and a small minidump.
//!
//! Everything here is best-effort; logging never replaces the OS termination.

#[cfg(windows)]
pub(crate) use imp::{current_thread_id, install};

#[cfg(not(windows))]
pub(crate) fn install() {}

#[cfg(not(windows))]
pub(crate) fn current_thread_id() -> u32 {
    0
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::AsRawHandle as _;
    use std::path::PathBuf;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};

    const EXCEPTION_EXECUTE_HANDLER: i32 = 1;
    const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
    const STATUS_ACCESS_VIOLATION: u32 = 0xC000_0005;
    const STATUS_STACK_OVERFLOW: u32 = 0xC000_00FD;

    const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: u32 = 0x0000_0004;
    const GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT: u32 = 0x0000_0002;
    const MINIDUMP_NORMAL_WITH_THREAD_INFO: u32 = 0x0000_1000;
    const MAX_KEPT_MINIDUMPS: usize = 5;
    const MAX_STACK_SCAN_BYTES: usize = 0x4000;
    const MAX_STACK_FRAMES: usize = 64;

    const CONTEXT_RSP_OFFSET: usize = 0x98;
    const CONTEXT_RBP_OFFSET: usize = 0xA0;
    const CONTEXT_RIP_OFFSET: usize = 0xF8;
    const CONTEXT_X64_BYTES: usize = 1232;

    static HANDLING: AtomicBool = AtomicBool::new(false);
    static STACK_OVERFLOW_LOGGED: AtomicBool = AtomicBool::new(false);
    /// Pre-opened append handle used by the stack-overflow handler without
    /// allocating. Kept open for the process lifetime; the log is rotated
    /// only before it is opened.
    static STACK_LOG: OnceLock<std::fs::File> = OnceLock::new();

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }

    #[repr(C)]
    struct ExceptionRecord {
        exception_code: u32,
        exception_flags: u32,
        exception_record: *mut ExceptionRecord,
        exception_address: *mut c_void,
        number_parameters: u32,
        _alignment: u32,
        exception_information: [usize; 15],
    }

    #[repr(C)]
    struct ExceptionPointers {
        exception_record: *mut ExceptionRecord,
        context_record: *mut Context,
    }

    /// Opaque x64 `CONTEXT` storage. Only the integer register fields we read
    /// are accessed, through `context_u64`; the full block is passed to
    /// dbghelp-compatible helpers unchanged.
    #[repr(C, align(16))]
    struct Context {
        bytes: [u8; CONTEXT_X64_BYTES],
    }

    /// `SYMBOL_INFOW` with room for 512 UTF-16 code units in `Name`.
    #[repr(C)]
    struct SymbolInfo {
        size_of_struct: u32,
        type_index: u32,
        reserved: [u64; 2],
        index: u32,
        size: u32,
        mod_base: u64,
        flags: u32,
        value: u64,
        address: u64,
        reg: u32,
        scope: u32,
        tag: u32,
        name_len: u32,
        max_name_len: u32,
        name: [u16; 512],
    }

    #[repr(C)]
    struct ImagehlpLine64 {
        size_of_struct: u32,
        key: u32,
        line_number: u32,
        _padding: u32,
        file_name: *mut u16,
    }

    type UnhandledExceptionFilter = unsafe extern "system" fn(*mut ExceptionPointers) -> i32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
        fn GetCurrentProcessId() -> u32;
        fn GetSystemTime(time: *mut SystemTime);
        fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, filename: *mut u16, size: u32) -> u32;
        fn SetUnhandledExceptionFilter(filter: Option<UnhandledExceptionFilter>) -> *mut c_void;
        fn AddVectoredExceptionHandler(
            first: u32,
            handler: Option<unsafe extern "system" fn(*mut ExceptionPointers) -> i32>,
        ) -> *mut c_void;
        fn ReadProcessMemory(
            process: *mut c_void,
            base: *const c_void,
            buffer: *mut c_void,
            size: usize,
            read: *mut usize,
        ) -> i32;
        fn WriteFile(
            file: *mut c_void,
            buffer: *const c_void,
            bytes: u32,
            written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }

    #[link(name = "dbghelp")]
    unsafe extern "system" {
        fn SymSetOptions(options: u32) -> u32;
        fn SymInitializeW(process: *mut c_void, search_path: *const u16, invade: i32) -> i32;
        fn SymCleanup(process: *mut c_void) -> i32;
        fn SymFromAddrW(
            process: *mut c_void,
            address: u64,
            displacement: *mut u64,
            symbol: *mut SymbolInfo,
        ) -> i32;
        fn SymGetLineFromAddrW64(
            process: *mut c_void,
            address: u64,
            displacement: *mut u32,
            line: *mut ImagehlpLine64,
        ) -> i32;
        fn MiniDumpWriteDump(
            process: *mut c_void,
            process_id: u32,
            file: *mut c_void,
            dump_type: u32,
            exception: *mut ExceptionPointers,
            user_stream: *mut c_void,
            callback: *mut c_void,
        ) -> i32;
    }

    /// `GetCurrentProcess` pseudo-handle.
    const CURRENT_PROCESS: *mut c_void = (-1isize) as *mut c_void;
    const SYMOPT_UNDNAME: u32 = 0x0000_0002;
    const SYMOPT_DEFERRED_LOADS: u32 = 0x0000_0004;
    const SYMOPT_LOAD_LINES: u32 = 0x0000_0010;
    const SYMOPT_FAIL_CRITICAL_ERRORS: u32 = 0x0000_0200;
    const SYMOPT_NO_PROMPTS: u32 = 0x0008_0000;

    pub(crate) fn current_thread_id() -> u32 {
        // SAFETY: GetCurrentThreadId has no preconditions.
        unsafe { GetCurrentThreadId() }
    }

    /// Installs the unhandled-exception filter and the stack-overflow vectored
    /// handler. Safe to call once on the main thread at startup.
    pub(crate) fn install() {
        // Make sure the log file exists and is small before keeping a handle
        // open for the allocation-free stack-overflow path.
        crate::editor::diagnostics::rotate_crash_log_if_needed(0);
        let path = crate::editor::diagnostics::crash_log_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let _ = STACK_LOG.set(file);
        }
        // SAFETY: both callbacks are valid `extern "system"` functions with the
        // documented Win32 signature and live for the whole process lifetime.
        unsafe {
            AddVectoredExceptionHandler(1, Some(stack_overflow_vectored));
            SetUnhandledExceptionFilter(Some(unhandled_exception_filter));
        }
    }

    /// Vectored handler runs before SEH and is the only reliable place to note a
    /// stack overflow: no allocation, no Rust formatting, just a static line.
    unsafe extern "system" fn stack_overflow_vectored(pointers: *mut ExceptionPointers) -> i32 {
        if pointers.is_null() {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        // SAFETY: Windows passed a valid EXCEPTION_POINTERS for this callback.
        let record = unsafe { (*pointers).exception_record };
        if record.is_null() || unsafe { (*record).exception_code } != STATUS_STACK_OVERFLOW {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        if STACK_OVERFLOW_LOGGED.swap(true, Ordering::SeqCst) {
            return EXCEPTION_CONTINUE_SEARCH;
        }
        if let Some(file) = STACK_LOG.get() {
            let mut line = [0u8; 128];
            let prefix = b"\n=== native crash: STATUS_STACK_OVERFLOW (0xc00000fd) thread=";
            let mut len = 0;
            for &byte in prefix {
                if len < line.len() {
                    line[len] = byte;
                    len += 1;
                }
            }
            let mut tid = unsafe { GetCurrentThreadId() } as u64;
            let mut digits = [0u8; 20];
            let mut n = 0;
            loop {
                digits[n] = b'0' + (tid % 10) as u8;
                n += 1;
                tid /= 10;
                if tid == 0 || n == digits.len() {
                    break;
                }
            }
            while n > 0 && len < line.len() {
                n -= 1;
                line[len] = digits[n];
                len += 1;
            }
            if len + 2 <= line.len() {
                line[len] = b'\n';
                len += 1;
            }
            let mut written = 0u32;
            // SAFETY: `file` is open for append for the process lifetime and
            // `line`/`written` are valid for this call.
            unsafe {
                WriteFile(
                    file.as_raw_handle() as *mut c_void,
                    line.as_ptr() as *const c_void,
                    len as u32,
                    &mut written,
                    std::ptr::null_mut(),
                );
            }
        }
        // Let the OS continue with its normal SEH/unwind path (and minidump/WER).
        EXCEPTION_CONTINUE_SEARCH
    }

    unsafe extern "system" fn unhandled_exception_filter(pointers: *mut ExceptionPointers) -> i32 {
        if HANDLING.swap(true, Ordering::SeqCst) {
            return EXCEPTION_EXECUTE_HANDLER;
        }
        // Never unwind across the `extern "system"` boundary.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // SAFETY: Windows passes the exception/context pointers for this
            // crash; `handle` only reads them for the duration of the call.
            if let Some(text) = unsafe { describe_crash(pointers) } {
                crate::editor::diagnostics::append_crash_log(&text);
            }
        }));
        EXCEPTION_EXECUTE_HANDLER
    }

    fn context_u64(context: &Context, offset: usize) -> u64 {
        let mut bytes = [0u8; 8];
        if offset + 8 <= context.bytes.len() {
            bytes.copy_from_slice(&context.bytes[offset..offset + 8]);
        }
        u64::from_le_bytes(bytes)
    }

    fn read_u64(address: u64) -> Option<u64> {
        let mut value = 0u64;
        let mut read = 0usize;
        // SAFETY: ReadProcessMemory validates the address and returns false on
        // unreadable pages; `value`/`read` are valid for the duration.
        let ok = unsafe {
            ReadProcessMemory(
                CURRENT_PROCESS,
                address as *const c_void,
                (&mut value as *mut u64).cast::<c_void>(),
                8,
                &mut read,
            )
        };
        (ok != 0 && read == 8).then_some(value)
    }

    fn module_of(address: usize) -> Option<(String, u64)> {
        let mut module: *mut c_void = std::ptr::null_mut();
        // SAFETY: FROM_ADDRESS makes `address` a code/data address, not a
        // pointer to a string; `module` is a valid out pointer.
        let ok = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                address as *const u16,
                &mut module,
            )
        };
        if ok == 0 || module.is_null() {
            return None;
        }
        let mut buffer = [0u16; 520];
        // SAFETY: `buffer` is writable for `buffer.len()` UTF-16 units.
        let len = unsafe { GetModuleFileNameW(module, buffer.as_mut_ptr(), buffer.len() as u32) }
            as usize;
        if len == 0 || len >= buffer.len() {
            return None;
        }
        let name = String::from_utf16_lossy(&buffer[..len]);
        Some((name, address as u64 - module as u64))
    }

    fn module_offset_text(address: usize) -> String {
        match module_of(address) {
            Some((path, offset)) => {
                let name = std::path::Path::new(&path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(&path);
                format!("{name}+0x{offset:x}")
            }
            None => format!("0x{address:x}"),
        }
    }

    struct SymbolSession {
        active: bool,
    }

    impl SymbolSession {
        fn start() -> Self {
            const OPTIONS: u32 = SYMOPT_UNDNAME
                | SYMOPT_DEFERRED_LOADS
                | SYMOPT_LOAD_LINES
                | SYMOPT_FAIL_CRITICAL_ERRORS
                | SYMOPT_NO_PROMPTS;
            let search_path = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|parent| parent.to_owned()))
                .map(|dir| {
                    dir.as_os_str()
                        .encode_wide()
                        .chain(std::iter::once(0))
                        .collect::<Vec<u16>>()
                });
            // SAFETY: dbghelp is initialized for this process; the search path
            // is either null or a NUL-terminated UTF-16 buffer alive for the call.
            let active = unsafe {
                SymSetOptions(OPTIONS);
                SymInitializeW(
                    CURRENT_PROCESS,
                    search_path
                        .as_ref()
                        .map_or(std::ptr::null(), |path| path.as_ptr()),
                    1,
                ) != 0
            };
            Self { active }
        }

        fn symbolize(&self, address: usize) -> String {
            let base = module_offset_text(address);
            if !self.active {
                return base;
            }
            // SAFETY: all dbghelp buffers are valid; zeroing the fixed-size
            // symbol info before the call leaves a NUL after NameLen.
            let (symbol, line) = unsafe {
                let mut info = SymbolInfo {
                    size_of_struct: 88,
                    type_index: 0,
                    reserved: [0; 2],
                    index: 0,
                    size: 0,
                    mod_base: 0,
                    flags: 0,
                    value: 0,
                    address: 0,
                    reg: 0,
                    scope: 0,
                    tag: 0,
                    name_len: 0,
                    max_name_len: 512,
                    name: [0; 512],
                };
                let mut displacement = 0u64;
                let mut symbol = if SymFromAddrW(
                    CURRENT_PROCESS,
                    address as u64,
                    &mut displacement,
                    &mut info,
                ) != 0
                {
                    let len = info
                        .name
                        .iter()
                        .position(|&unit| unit == 0)
                        .unwrap_or(0)
                        .min(info.name.len());
                    let name = String::from_utf16_lossy(&info.name[..len]);
                    if name.is_empty() {
                        String::new()
                    } else if displacement == 0 {
                        name
                    } else {
                        format!("{name}+0x{displacement:x}")
                    }
                } else {
                    String::new()
                };
                if symbol.len() > 200 {
                    symbol.truncate(200);
                    symbol.push_str("...");
                }
                let mut line = String::new();
                let mut line_info = ImagehlpLine64 {
                    size_of_struct: 24,
                    key: 0,
                    line_number: 0,
                    _padding: 0,
                    file_name: std::ptr::null_mut(),
                };
                let mut line_disp = 0u32;
                if SymGetLineFromAddrW64(
                    CURRENT_PROCESS,
                    address as u64,
                    &mut line_disp,
                    &mut line_info,
                ) != 0
                    && !line_info.file_name.is_null()
                {
                    let mut units = Vec::new();
                    for index in 0..512usize {
                        // SAFETY: dbghelp owns a NUL-terminated UTF-16 string;
                        // cap the scan defensively at 512 units.
                        let unit = *line_info.file_name.add(index);
                        if unit == 0 {
                            break;
                        }
                        units.push(unit);
                    }
                    if !units.is_empty() {
                        let path = String::from_utf16_lossy(&units);
                        let file = std::path::Path::new(&path)
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("?");
                        line = format!("{file}:{}", line_info.line_number);
                    }
                }
                (symbol, line)
            };
            match (symbol.is_empty(), line.is_empty()) {
                (true, true) => base,
                (false, true) => format!("{base} {symbol}"),
                (true, false) => format!("{base} ({line})"),
                (false, false) => format!("{base} {symbol} ({line})"),
            }
        }
    }

    impl Drop for SymbolSession {
        fn drop(&mut self) {
            if self.active {
                // SAFETY: matches the successful SymInitializeW above.
                unsafe {
                    SymCleanup(CURRENT_PROCESS);
                }
            }
        }
    }

    fn format_time() -> String {
        let mut time = SystemTime {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        // SAFETY: `time` is a valid SYSTEMTIME out buffer.
        unsafe {
            GetSystemTime(&mut time);
        }
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} UTC",
            time.year, time.month, time.day, time.hour, time.minute, time.second, time.milliseconds
        )
    }

    fn exception_code_name(code: u32) -> &'static str {
        match code {
            0xC000_0005 => "ACCESS_VIOLATION",
            0xC000_0409 => "STACK_BUFFER_OVERRUN",
            0xC000_041D => "FATAL_USER_CALLBACK_EXCEPTION",
            0xC000_00FD => "STACK_OVERFLOW",
            0xC000_0094 => "INTEGER_DIVIDE_BY_ZERO",
            0xC000_001D => "ILLEGAL_INSTRUCTION",
            0x8000_0003 => "BREAKPOINT",
            _ => "UNKNOWN",
        }
    }

    fn access_kind(information: [usize; 15]) -> &'static str {
        match information[0] {
            0 => "read",
            1 => "write",
            8 => "execute",
            _ => "unknown",
        }
    }

    fn stack_addresses(context: &Context) -> Vec<usize> {
        let mut frames = Vec::new();
        let rip = context_u64(context, CONTEXT_RIP_OFFSET) as usize;
        if rip != 0 {
            frames.push(rip);
        }
        // RBP chain when the faulting frame happens to keep a frame pointer.
        let mut rbp = context_u64(context, CONTEXT_RBP_OFFSET);
        for _ in 0..24 {
            if rbp == 0 || rbp % 8 != 0 {
                break;
            }
            let Some(saved) = read_u64(rbp) else {
                break;
            };
            let Some(ret) = read_u64(rbp + 8) else {
                break;
            };
            let ret = ret as usize;
            if ret == 0 || module_of(ret).is_none() {
                break;
            }
            if !frames.contains(&ret) && frames.len() < MAX_STACK_FRAMES {
                frames.push(ret);
            }
            if saved <= rbp || saved.saturating_sub(rbp) > 0x10_0000 {
                break;
            }
            rbp = saved;
        }
        // Conservative stack scan: catches release/debug frames without RBP
        // chains. Values are filtered to mapped modules; data that looks like a
        // code pointer may appear, so the report labels this section.
        let rsp = context_u64(context, CONTEXT_RSP_OFFSET);
        let mut scanned = Vec::new();
        let mut offset = 0usize;
        while offset < MAX_STACK_SCAN_BYTES && scanned.len() < MAX_STACK_FRAMES {
            let address = rsp.saturating_add(offset as u64);
            // Read page-aligned chunks so one unreadable page does not hide
            // later stack pages.
            let page_offset = address & 0xfff;
            let chunk = (0x1000 - page_offset) as usize;
            let mut buffer = [0u8; 0x1000];
            let mut read = 0usize;
            // SAFETY: `buffer` is valid for `chunk` bytes; ReadProcessMemory
            // reports failure instead of faulting on unreadable pages.
            let ok = unsafe {
                ReadProcessMemory(
                    CURRENT_PROCESS,
                    address as *const c_void,
                    buffer.as_mut_ptr().cast::<c_void>(),
                    chunk,
                    &mut read,
                )
            };
            if ok != 0 {
                let mut index = 0usize;
                while index + 8 <= read && scanned.len() < MAX_STACK_FRAMES {
                    let mut bytes = [0u8; 8];
                    bytes.copy_from_slice(&buffer[index..index + 8]);
                    let value = u64::from_le_bytes(bytes) as usize;
                    if value != 0
                        && !frames.contains(&value)
                        && !scanned.contains(&value)
                        && module_of(value).is_some()
                    {
                        scanned.push(value);
                    }
                    index += 8;
                }
            }
            offset = offset.saturating_add(chunk.max(8));
        }
        // Keep exception/context-derived frame first, then RBP chain, then scan.
        frames.extend(scanned);
        frames
    }

    fn write_minidump(pointers: *mut ExceptionPointers) -> Option<PathBuf> {
        let log_path = crate::editor::diagnostics::crash_log_path();
        let dir = log_path.parent()?.join("crashes");
        std::fs::create_dir_all(&dir).ok()?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or(0);
        let pid = unsafe { GetCurrentProcessId() };
        let path = dir.join(format!("editor-crash-{stamp}-{pid}.dmp"));
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&path)
            .ok()?;
        // SAFETY: valid process/file handles and exception pointers for this
        // crash; MiniDumpWriteDump copies them synchronously.
        let ok = unsafe {
            MiniDumpWriteDump(
                CURRENT_PROCESS,
                pid,
                file.as_raw_handle() as *mut c_void,
                MINIDUMP_NORMAL_WITH_THREAD_INFO,
                pointers,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        drop(file);
        if ok == 0 {
            let _ = std::fs::remove_file(&path);
            return None;
        }
        prune_minidumps(&dir);
        Some(path)
    }

    fn prune_minidumps(dir: &std::path::Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut dumps: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("dmp"))
            .collect();
        dumps.sort();
        if dumps.len() <= MAX_KEPT_MINIDUMPS {
            return;
        }
        let remove = dumps.len() - MAX_KEPT_MINIDUMPS;
        for path in dumps.into_iter().take(remove) {
            let _ = std::fs::remove_file(path);
        }
    }

    unsafe fn describe_crash(pointers: *mut ExceptionPointers) -> Option<String> {
        if pointers.is_null() {
            return None;
        }
        // SAFETY: `pointers` is the EXCEPTION_POINTERS passed by the OS; both
        // records are valid for the duration of the unhandled filter call.
        let (record, context) =
            unsafe { ((*pointers).exception_record, (*pointers).context_record) };
        if record.is_null() || context.is_null() {
            return None;
        }
        // SAFETY: non-null and valid per the filter contract.
        let record = unsafe { &*record };
        let context = unsafe { &*context };
        let thread_id = unsafe { GetCurrentThreadId() };
        let address = record.exception_address as usize;
        let module = module_of(address).map(|(path, offset)| {
            let name = std::path::Path::new(&path)
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
                .unwrap_or(path);
            (name, offset)
        });
        let minidump = write_minidump(pointers);
        let mut text = String::new();
        let cursor = crate::editor::diagnostics::cursor();
        text.push_str(&format!(
            "\n=== native crash {} thread={} code=0x{:08x} ({}) ===\n",
            format_time(),
            thread_id,
            record.exception_code,
            exception_code_name(record.exception_code),
        ));
        text.push_str(&format!(
            "pid={} exception_address=0x{address:x} flags=0x{:08x}",
            unsafe { GetCurrentProcessId() },
            record.exception_flags,
        ));
        if let Some((name, offset)) = &module {
            text.push_str(&format!(" module={name}+0x{offset:x}"));
        }
        text.push('\n');
        if let Some((x, y)) = cursor {
            text.push_str(&format!("last_cursor=({x},{y})\n"));
        }
        let params = record.number_parameters.min(15) as usize;
        if record.exception_code == STATUS_ACCESS_VIOLATION && params >= 2 {
            text.push_str(&format!(
                "access={} target=0x{:x}\n",
                access_kind(record.exception_information),
                record.exception_information[1] as usize,
            ));
        } else if params > 0 {
            text.push_str("exception_information=");
            for index in 0..params {
                if index > 0 {
                    text.push(' ');
                }
                text.push_str(&format!("0x{:x}", record.exception_information[index]));
            }
            text.push('\n');
        }
        if let Some(dump) = &minidump {
            text.push_str(&format!("minidump={}\n", dump.display()));
        } else {
            text.push_str("minidump=unavailable\n");
        }
        text.push_str("--- native stack (symbolized when PDB is next to the exe) ---\n");
        let session = SymbolSession::start();
        let frames = stack_addresses(context);
        for (index, frame) in frames.iter().enumerate() {
            text.push_str(&format!(
                "{index:02} {} {}\n",
                module_offset_text(*frame),
                session.symbolize(*frame),
            ));
        }
        text.push_str("--- recent editor / RAI-AGENT / OpenCode activity ---\n");
        let breadcrumbs = crate::editor::diagnostics::history();
        for line in breadcrumbs {
            text.push_str(&line);
            text.push('\n');
        }
        Some(text)
    }
}
