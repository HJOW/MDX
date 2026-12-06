//! WebAssembly (`wasmi`) 코드 확장 런타임, 호스트 API, 메모리/연료 제한 (PLAN.md 10.3, 10.4).
//!
//! ## 호스트 ABI (`"mdx"` 네임스페이스)
//! 게스트 WASM 모듈은 선형 메모리(`"memory"`) 를 내보내고 다음 호스트 함수를 임포트할 수 있다:
//! - `mdx_notify(ptr: i32, len: i32)` — 상태 표시줄 알림 출력
//! - `mdx_log(ptr: i32, len: i32)` — 확장 로그 기록
//! - `mdx_get_text_len() -> i32` — 활성 문서 UTF-8 바이트 길이 (없으면 -1)
//! - `mdx_get_text(out_ptr: i32, out_cap: i32) -> i32` — 활성 문서 본문 복사, 실제 기록 길이 반환 (부족하면 -1)
//! - `mdx_replace_range(start: i32, end: i32, ptr: i32, len: i32) -> i32` — 바이트 범위 교체 (성공 0, 실패 -1)
//! - `mdx_get_command(out_ptr: i32, out_cap: i32) -> i32` — 실행 중인 커맨드 ID 문자열 복사
//! - `mdx_get_args(out_ptr: i32, out_cap: i32) -> i32` — JSON 인자 문자열 복사
//! - `mdx_set_result(ptr: i32, len: i32) -> i32` — JSON/텍스트 반환 결과 설정
//! - `mdx_execute_command(id_ptr: i32, id_len: i32, args_ptr: i32, args_len: i32) -> i32` — 에디터 커맨드 실행

use std::sync::Arc;

use mdx_core::memory::BudgetTracker;
use serde_json::{Value, json};
use wasmi::{Caller, Config, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder};

/// 단일 WASM 확장 인스턴스 선형 메모리 상한 (8MB) — 전체 `BudgetKind::Extensions` (32MB) 내에서 운용
pub const MAX_EXT_MEMORY_BYTES: usize = 8 * 1024 * 1024;

/// 단일 WASM 커맨드 실행 시 허용되는 최대 연료(명령어) 수 — 무한 루프 방지 (10.4)
pub const MAX_EXT_FUEL: u64 = 5_000_000;

/// WASM 확장이 에디터 상태에 접근할 때 사용하는 호스트 콜백 인터페이스 (10.3)
pub trait ExtensionHostBridge {
    /// 현재 활성 문서 전체 UTF-8 텍스트를 반환한다.
    fn active_text(&self) -> Option<String>;
    /// 현재 활성 문서의 바이트 범위를 교체한다.
    fn replace_range(&mut self, start_byte: usize, end_byte: usize, text: &str) -> Result<(), String>;
    /// 에디터 상태 표시줄에 알림을 띄운다.
    fn notify(&mut self, msg: &str);
    /// 등록된 에디터 커맨드를 실행한다.
    fn execute_command(&mut self, id: &str, args: Value) -> Result<Value, String>;
}

/// 컴파일 완료된 단일 WASM 확장 모듈
#[derive(Clone)]
pub struct LoadedWasmModule {
    /// 확장 ID
    pub extension_id: String,
    /// 연료 제한이 활성화된 wasmi 엔진
    engine: Arc<Engine>,
    /// 검증·컴파일된 모듈
    module: Module,
    /// 모듈 코드 바이트 예약량 (BudgetKind::Extensions)
    reserved_bytes: u64,
    budget: Arc<BudgetTracker>,
}

impl std::fmt::Debug for LoadedWasmModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadedWasmModule")
            .field("extension_id", &self.extension_id)
            .field("reserved_bytes", &self.reserved_bytes)
            .finish()
    }
}

impl Drop for LoadedWasmModule {
    fn drop(&mut self) {
        self.budget.release(self.reserved_bytes);
    }
}

/// wasmi Store 내부 상태
struct WasmCallState<'a> {
    limits: StoreLimits,
    command_id: String,
    args_json: String,
    guest_memory: Option<Memory>,
    result_text: Option<String>,
    logs: Vec<String>,
    bridge: &'a mut dyn ExtensionHostBridge,
}

impl LoadedWasmModule {
    /// `.wasm` 바이트열을 검증·컴파일해 모듈을 생성한다. (`BudgetKind::Extensions` 예산 준수)
    pub fn from_bytes(extension_id: impl Into<String>, wasm_bytes: &[u8], budget: Arc<BudgetTracker>) -> Result<Self, String> {
        let ext_id = extension_id.into();
        let reserve = wasm_bytes.len().max(64 * 1024) as u64;
        if !budget.try_reserve(reserve) {
            return Err(format!(
                "확장 메모리 예산(Extensions) 부족으로 '{ext_id}' WASM 모듈을 로드할 수 없습니다."
            ));
        }
        let mut cfg = Config::default();
        cfg.consume_fuel(true);
        let engine = Arc::new(Engine::new(&cfg));
        let module = match Module::new(&engine, wasm_bytes) {
            Ok(m) => m,
            Err(e) => {
                budget.release(reserve);
                return Err(format!("WASM 모듈 컴파일 실패: {e}"));
            }
        };
        Ok(LoadedWasmModule {
            extension_id: ext_id,
            engine,
            module,
            reserved_bytes: reserve,
            budget,
        })
    }

    /// WASM 확장의 커맨드 함수를 실행한다. (연료·메모리 제한 적용)
    pub fn invoke(
        &self,
        command_id: &str,
        args: &Value,
        bridge: &mut dyn ExtensionHostBridge,
    ) -> Result<Value, String> {
        // 인스턴스 작업 메모리 예약을 BudgetKind::Extensions 에서 임시 확보
        const INSTANCE_OVERHEAD: u64 = 1024 * 1024;
        if !self.budget.try_reserve(INSTANCE_OVERHEAD) {
            return Err("확장 실행 메모리 예산(Extensions)이 부족합니다.".into());
        }
        let _guard = ReleaseOnDrop {
            budget: &self.budget,
            amount: INSTANCE_OVERHEAD,
        };

        let limits = StoreLimitsBuilder::new()
            .memory_size(MAX_EXT_MEMORY_BYTES)
            .memories(1)
            .instances(1)
            .build();
        let state = WasmCallState {
            limits,
            command_id: command_id.to_string(),
            args_json: serde_json::to_string(args).unwrap_or_else(|_| "{}".into()),
            guest_memory: None,
            result_text: None,
            logs: Vec::new(),
            bridge,
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store
            .set_fuel(MAX_EXT_FUEL)
            .map_err(|e| format!("WASM 연료 설정 실패: {e}"))?;

        let mut linker: Linker<WasmCallState<'_>> = Linker::new(&self.engine);
        bind_host_functions(&mut linker)?;

        let instance = linker
            .instantiate_and_start(&mut store, &self.module)
            .map_err(|e| format!("WASM 인스턴스 생성 실패: {e}"))?;
        let mem = instance.get_memory(&store, "memory");
        store.data_mut().guest_memory = mem;

        // 내보낸 진입 함수 탐색: 1) 커맨드 접미사(`sayHello`), 2) `mdx_run`, 3) `run`
        let suffix = command_id
            .strip_prefix(&format!("{}.", self.extension_id))
            .unwrap_or(command_id);
        let export_candidates = [suffix, "mdx_run", "run"];

        let mut called = false;
        let mut exit_code = 0i32;
        for name in export_candidates {
            if let Ok(f) = instance.get_typed_func::<(), i32>(&store, name) {
                exit_code = f.call(&mut store, ()).map_err(format_wasm_trap)?;
                called = true;
                break;
            }
            if let Ok(f) = instance.get_typed_func::<(), ()>(&store, name) {
                f.call(&mut store, ()).map_err(format_wasm_trap)?;
                called = true;
                break;
            }
        }
        if !called {
            return Err(format!(
                "WASM 모듈에서 내보낸 함수({}, mdx_run, run)를 찾을 수 없습니다",
                suffix
            ));
        }
        if exit_code < 0 {
            return Err(format!("확장 커맨드가 오류 코드 {exit_code} 를 반환했습니다"));
        }

        let res_data = store.data();
        if let Some(txt) = &res_data.result_text {
            let parsed = serde_json::from_str::<Value>(txt).unwrap_or_else(|_| json!({ "text": txt }));
            Ok(parsed)
        } else {
            Ok(json!({ "ok": true, "logs": res_data.logs }))
        }
    }
}

struct ReleaseOnDrop<'a> {
    budget: &'a BudgetTracker,
    amount: u64,
}

impl Drop for ReleaseOnDrop<'_> {
    fn drop(&mut self) {
        self.budget.release(self.amount);
    }
}

fn format_wasm_trap(err: wasmi::Error) -> String {
    let msg = err.to_string();
    if msg.contains("fuel") || msg.contains("Fuel") {
        format!("확장 실행 시간(연료) 제한 초과로 중단되었습니다: {msg}")
    } else if msg.contains("memory") {
        format!("확장 메모리 제한 초과로 중단되었습니다: {msg}")
    } else {
        format!("WASM 실행 오류: {msg}")
    }
}

/// WASM `"mdx"` 호스트 함수를 `Linker` 에 등록한다.
fn bind_host_functions(linker: &mut Linker<WasmCallState<'_>>) -> Result<(), String> {
    fn reg<T, E: std::fmt::Display>(res: Result<T, E>) -> Result<(), String> {
        res.map(|_| ()).map_err(|e| format!("WASM 호스트 함수 등록 실패: {e}"))
    }

    reg(linker.func_wrap("mdx", "mdx_notify", |mut caller: Caller<'_, WasmCallState<'_>>, ptr: i32, len: i32| {
        if let Some(msg) = read_guest_utf8(&mut caller, ptr, len) {
            caller.data_mut().bridge.notify(&msg);
        }
    }))?;

    reg(linker.func_wrap("mdx", "mdx_log", |mut caller: Caller<'_, WasmCallState<'_>>, ptr: i32, len: i32| {
        if let Some(msg) = read_guest_utf8(&mut caller, ptr, len) {
            eprintln!("[mdx-ext] {msg}");
            caller.data_mut().logs.push(msg);
        }
    }))?;

    reg(linker.func_wrap("mdx", "mdx_get_text_len", |caller: Caller<'_, WasmCallState<'_>>| -> i32 {
        match caller.data().bridge.active_text() {
            Some(t) => i32::try_from(t.len()).unwrap_or(i32::MAX),
            None => -1,
        }
    }))?;

    reg(linker.func_wrap(
        "mdx",
        "mdx_get_text",
        |mut caller: Caller<'_, WasmCallState<'_>>, out_ptr: i32, out_cap: i32| -> i32 {
            let Some(text) = caller.data().bridge.active_text() else {
                return -1;
            };
            write_guest_bytes(&mut caller, out_ptr, out_cap, text.as_bytes())
        },
    ))?;

    reg(linker.func_wrap(
        "mdx",
        "mdx_replace_range",
        |mut caller: Caller<'_, WasmCallState<'_>>, start: i32, end: i32, ptr: i32, len: i32| -> i32 {
            let (Ok(s), Ok(e)) = (usize::try_from(start), usize::try_from(end)) else {
                return -1;
            };
            let Some(txt) = read_guest_utf8(&mut caller, ptr, len) else {
                return -1;
            };
            match caller.data_mut().bridge.replace_range(s, e, &txt) {
                Ok(()) => 0,
                Err(_) => -1,
            }
        },
    ))?;

    reg(linker.func_wrap(
        "mdx",
        "mdx_get_command",
        |mut caller: Caller<'_, WasmCallState<'_>>, out_ptr: i32, out_cap: i32| -> i32 {
            let cmd = caller.data().command_id.clone();
            write_guest_bytes(&mut caller, out_ptr, out_cap, cmd.as_bytes())
        },
    ))?;

    reg(linker.func_wrap(
        "mdx",
        "mdx_get_args",
        |mut caller: Caller<'_, WasmCallState<'_>>, out_ptr: i32, out_cap: i32| -> i32 {
            let args = caller.data().args_json.clone();
            write_guest_bytes(&mut caller, out_ptr, out_cap, args.as_bytes())
        },
    ))?;

    reg(linker.func_wrap(
        "mdx",
        "mdx_set_result",
        |mut caller: Caller<'_, WasmCallState<'_>>, ptr: i32, len: i32| -> i32 {
            let Some(txt) = read_guest_utf8(&mut caller, ptr, len) else {
                return -1;
            };
            caller.data_mut().result_text = Some(txt);
            0
        },
    ))?;

    reg(linker.func_wrap(
        "mdx",
        "mdx_execute_command",
        |mut caller: Caller<'_, WasmCallState<'_>>, id_ptr: i32, id_len: i32, args_ptr: i32, args_len: i32| -> i32 {
            let Some(id) = read_guest_utf8(&mut caller, id_ptr, id_len) else {
                return -1;
            };
            let args_val = if args_len > 0 {
                read_guest_utf8(&mut caller, args_ptr, args_len)
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                    .unwrap_or_else(|| json!({}))
            } else {
                json!({})
            };
            match caller.data_mut().bridge.execute_command(&id, args_val) {
                Ok(_) => 0,
                Err(_) => -1,
            }
        },
    ))?;

    Ok(())
}

/// 게스트 `"memory"` 에서 UTF-8 문자열을 읽는다.
fn read_guest_utf8(caller: &mut Caller<'_, WasmCallState<'_>>, ptr: i32, len: i32) -> Option<String> {
    let (Ok(offset), Ok(size)) = (usize::try_from(ptr), usize::try_from(len)) else {
        return None;
    };
    let mem = caller.data().guest_memory?;
    let mut buf = vec![0u8; size];
    mem.read(&*caller, offset, &mut buf).ok()?;
    String::from_utf8(buf).ok()
}

/// 게스트 `"memory"` 에 바이트열을 쓴다. 성공 시 기록된 바이트 수, 공간 부족/오류 시 -1.
fn write_guest_bytes(caller: &mut Caller<'_, WasmCallState<'_>>, out_ptr: i32, out_cap: i32, data: &[u8]) -> i32 {
    let (Ok(offset), Ok(cap)) = (usize::try_from(out_ptr), usize::try_from(out_cap)) else {
        return -1;
    };
    if data.len() > cap {
        return -1;
    }
    let Some(mem) = caller.data().guest_memory else {
        return -1;
    };
    if mem.write(&mut *caller, offset, data).is_err() {
        return -1;
    }
    i32::try_from(data.len()).unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdx_core::memory::BudgetKind;

    struct DummyBridge {
        text: String,
        notified: Vec<String>,
    }

    impl ExtensionHostBridge for DummyBridge {
        fn active_text(&self) -> Option<String> {
            Some(self.text.clone())
        }

        fn replace_range(&mut self, start_byte: usize, end_byte: usize, text: &str) -> Result<(), String> {
            self.text.replace_range(start_byte..end_byte, text);
            Ok(())
        }

        fn notify(&mut self, msg: &str) {
            self.notified.push(msg.to_string());
        }

        fn execute_command(&mut self, _id: &str, _args: Value) -> Result<Value, String> {
            Ok(json!({ "ok": true }))
        }
    }

    #[test]
    fn wasm_extension_reads_edits_notifies_and_respects_fuel_limit() {
        // 1) 문서를 읽고 앞부분을 수정하며 알림을 띄우는 WAT 모듈
        let wat = r#"
            (module
              (import "mdx" "mdx_notify" (func $notify (param i32 i32)))
              (import "mdx" "mdx_replace_range" (func $replace (param i32 i32 i32 i32) (result i32)))
              (import "mdx" "mdx_set_result" (func $set_res (param i32 i32) (result i32)))
              (memory (export "memory") 1)
              (data (i32.const 0) "hi-ext")
              (data (i32.const 16) "{\"changed\":true}")
              (func (export "sayHello") (result i32)
                (call $notify (i32.const 0) (i32.const 6))
                (drop (call $replace (i32.const 0) (i32.const 5) (i32.const 0) (i32.const 6)))
                (drop (call $set_res (i32.const 16) (i32.const 16)))
                (i32.const 0)
              )
            )
        "#;
        let wasm = wat::parse_str(wat).unwrap();
        let budget = Arc::new(BudgetTracker::new(BudgetKind::Extensions));
        let module = LoadedWasmModule::from_bytes("mdx.demo", &wasm, budget.clone()).unwrap();
        let mut bridge = DummyBridge {
            text: "hello world".into(),
            notified: Vec::new(),
        };
        let out = module.invoke("mdx.demo.sayHello", &json!({}), &mut bridge).unwrap();
        assert_eq!(out["changed"], true);
        assert_eq!(bridge.text, "hi-ext world");
        assert_eq!(bridge.notified, vec!["hi-ext".to_string()]);

        // 2) 무한 루프 WASM 모듈은 연료 제한(10.4)에 의해 안전하게 중단되어야 함
        let loop_wat = r#"
            (module
              (memory (export "memory") 1)
              (func (export "run") (loop $L (br $L)))
            )
        "#;
        let loop_wasm = wat::parse_str(loop_wat).unwrap();
        let loop_mod = LoadedWasmModule::from_bytes("mdx.loop", &loop_wasm, budget).unwrap();
        let err = loop_mod.invoke("mdx.loop.run", &json!({}), &mut bridge).unwrap_err();
        assert!(err.contains("연료") || err.contains("중단"), "unexpected err: {err}");
    }
}
