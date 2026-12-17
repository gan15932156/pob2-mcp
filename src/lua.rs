//! Minimal host for the LuaJIT runtime (`lua51.dll`) that ships with Path of Building.
//!
//! PoB's own DLL is loaded at run time rather than linking a second Lua, because PoB's native
//! modules (`lua-utf8.dll`) import their Lua API from that exact DLL.

use std::ffi::{CString, c_char, c_int, c_void};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{LazyLock, OnceLock};

use anyhow::{Context, Result, anyhow, bail};
use libloading::Library;

type State = *mut c_void;
type CFunction = unsafe extern "C" fn(State) -> c_int;

const GLOBALS_INDEX: c_int = -10002;

macro_rules! lua_api {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Api {
            $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
            _lib: Library,
        }
        impl Api {
            #[allow(non_snake_case)]
            unsafe fn load(lib: Library) -> Result<Self> {
                unsafe {
                    $(let $name = *lib
                        .get(concat!(stringify!($name), "\0").as_bytes())
                        .with_context(|| format!("lua51.dll has no {}", stringify!($name)))?;)*
                    Ok(Self { $($name,)* _lib: lib })
                }
            }
        }
    };
}

lua_api! {
    luaL_newstate: fn() -> State;
    luaL_openlibs: fn(State);
    luaL_loadbuffer: fn(State, *const c_char, usize, *const c_char) -> c_int;
    lua_pcall: fn(State, c_int, c_int, c_int) -> c_int;
    lua_tolstring: fn(State, c_int, *mut usize) -> *const c_char;
    lua_pushlstring: fn(State, *const c_char, usize);
    lua_pushcclosure: fn(State, CFunction, c_int);
    lua_pushnil: fn(State);
    lua_getfield: fn(State, c_int, *const c_char);
    lua_setfield: fn(State, c_int, *const c_char);
    lua_settop: fn(State, c_int);
    lua_close: fn(State);
}

static API: OnceLock<Api> = OnceLock::new();

/// A Lua state. Not `Send`: it must live and die on the thread that created it.
pub struct Lua {
    api: &'static Api,
    state: State,
}

impl Lua {
    pub fn new(dll: &Path) -> Result<Self> {
        if API.get().is_none() {
            let lib = unsafe { Library::new(dll) }
                .with_context(|| format!("could not load {}", dll.display()))?;
            let _ = API.set(unsafe { Api::load(lib) }?);
        }
        let api = API.get().expect("initialised above");
        let state = unsafe { (api.luaL_newstate)() };
        if state.is_null() {
            bail!("could not create a Lua state");
        }
        let lua = Self { api, state };
        unsafe { (api.luaL_openlibs)(state) };
        lua.register(c"__log", host_log);
        lua.register(c"Inflate", host_inflate);
        lua.register(c"Deflate", host_deflate);
        Ok(lua)
    }

    fn register(&self, name: &std::ffi::CStr, function: CFunction) {
        unsafe {
            (self.api.lua_pushcclosure)(self.state, function, 0);
            (self.api.lua_setfield)(self.state, GLOBALS_INDEX, name.as_ptr());
        }
    }

    /// Runs a chunk of Lua source.
    pub fn exec(&self, source: &str, name: &str) -> Result<()> {
        let chunk = CString::new(format!("@{name}"))?;
        let status = unsafe {
            (self.api.luaL_loadbuffer)(
                self.state,
                source.as_ptr().cast(),
                source.len(),
                chunk.as_ptr(),
            )
        };
        self.check(status)?;
        self.check(unsafe { (self.api.lua_pcall)(self.state, 0, 0, 0) })
    }

    /// Calls a global function that takes strings and returns one string.
    pub fn call(&self, function: &str, args: &[&str]) -> Result<String> {
        let function = CString::new(function)?;
        unsafe {
            (self.api.lua_getfield)(self.state, GLOBALS_INDEX, function.as_ptr());
            for arg in args {
                (self.api.lua_pushlstring)(self.state, arg.as_ptr().cast(), arg.len());
            }
        }
        self.check(unsafe { (self.api.lua_pcall)(self.state, args.len() as c_int, 1, 0) })?;
        self.pop_string()
            .ok_or_else(|| anyhow!("{function:?} did not return a string"))
    }

    fn check(&self, status: c_int) -> Result<()> {
        if status == 0 {
            return Ok(());
        }
        Err(anyhow!(
            self.pop_string().unwrap_or_else(|| "unknown Lua error".into())
        ))
    }

    fn pop_string(&self) -> Option<String> {
        let bytes = unsafe { read_bytes(self.api, self.state, -1) }
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned());
        unsafe { (self.api.lua_settop)(self.state, -2) };
        bytes
    }
}

impl Drop for Lua {
    fn drop(&mut self) {
        unsafe { (self.api.lua_close)(self.state) };
    }
}

unsafe fn read_bytes<'a>(api: &Api, state: State, index: c_int) -> Option<&'a [u8]> {
    let mut len = 0;
    let ptr = unsafe { (api.lua_tolstring)(state, index, &mut len) };
    (!ptr.is_null()).then(|| unsafe { std::slice::from_raw_parts(ptr.cast(), len) })
}

unsafe extern "C" fn host_log(state: State) -> c_int {
    static ENABLED: LazyLock<bool> = LazyLock::new(|| std::env::var_os("POB2_LOG").is_some());
    let api = API.get().expect("a running state implies a loaded API");
    if let Some(text) = unsafe { read_bytes(api, state, 1) }.filter(|_| *ENABLED) {
        let _ = writeln!(std::io::stderr(), "[pob] {}", String::from_utf8_lossy(text));
    }
    0
}

unsafe extern "C" fn host_inflate(state: State) -> c_int {
    unsafe { transform(state, inflate) }
}

unsafe extern "C" fn host_deflate(state: State) -> c_int {
    unsafe { transform(state, deflate) }
}

unsafe fn transform(state: State, f: fn(&[u8]) -> std::io::Result<Vec<u8>>) -> c_int {
    let api = API.get().expect("a running state implies a loaded API");
    match unsafe { read_bytes(api, state, 1) }.map(f) {
        Some(Ok(out)) => unsafe { (api.lua_pushlstring)(state, out.as_ptr().cast(), out.len()) },
        _ => unsafe { (api.lua_pushnil)(state) },
    }
    1
}

/// Decompresses zlib or gzip data, as SimpleGraphic's `Inflate` does.
pub fn inflate(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    if data.starts_with(&[0x1f, 0x8b]) {
        flate2::read::MultiGzDecoder::new(data).read_to_end(&mut out)?;
    } else {
        flate2::read::ZlibDecoder::new(data).read_to_end(&mut out)?;
    }
    Ok(out)
}

pub fn deflate(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(data)?;
    encoder.finish()
}
