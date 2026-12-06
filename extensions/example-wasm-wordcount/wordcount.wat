;; WASM 코드 확장 예제 (WAT 소스)
;;
;; 활성 문서의 바이트 길이(mdx_get_text_len) 를 읽고
;; "WASM WordCount 실행" 알림 및 JSON 결과를 반환한다.
(module
  (import "mdx" "mdx_get_text_len" (func $get_len (result i32)))
  (import "mdx" "mdx_notify" (func $notify (param i32 i32)))
  (import "mdx" "mdx_set_result" (func $set_result (param i32 i32) (result i32)))

  (memory (export "memory") 1)
  ;; 오프셋 0: 알림 문구 (21바이트: "WASM WordCount 실행")
  (data (i32.const 0) "WASM WordCount \ec\8b\a4\ed\96\89")
  ;; 오프셋 32: 결과 JSON (25바이트)
  (data (i32.const 32) "{\"ok\":true,\"from\":\"wasm\"}")

  (func (export "count") (result i32)
    (local $len i32)
    (local.set $len (call $get_len))
    (call $notify (i32.const 0) (i32.const 21))
    (drop (call $set_result (i32.const 32) (i32.const 25)))
    (local.get $len)
  )
)
