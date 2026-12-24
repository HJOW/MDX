# MDX 로컬 MCP 설정 안내

`mdx-mcp` 는 MDX 에디터의 **모든 내장 커맨드**와 **열린 문서 리소스**를 표준 MCP(Model Context Protocol, stdio JSON-RPC 2.0) 로 노출합니다.

```text
MCP 클라이언트 ──(stdio)──▶ mdx-mcp ──(로컬 IPC)──▶ 실행 중인 MDX (또는 mdx --headless-mcp)
```

---

## 1. 클라이언트별 설정 예시

> 아래 `<경로>` 를 실제 배포 폴더의 `mdx-mcp.exe` (Windows) 또는 `mdx-mcp` (Linux) 경로로 바꾸세요.  
> `mdx` 본체와 `mdx-mcp` 는 반드시 **같은 폴더**에 있어야 자동 실행/헤드리스 폴백이 동작합니다.

### Claude Desktop (`claude_desktop_config.json`)
```json
{
  "mcpServers": {
    "mdx": {
      "command": "C:\\Program Files\\MDX\\mdx-mcp.exe",
      "args": []
    }
  }
}
```

### VS Code / Cursor (`.vscode/mcp.json` 또는 `.cursor/mcp.json`)
```json
{
  "servers": {
    "mdx": {
      "type": "stdio",
      "command": "C:\\Program Files\\MDX\\mdx-mcp.exe",
      "args": []
    }
  }
}
```

### Linux / 헤드리스 전용 실행 (`--headless`)
GUI 창을 띄우지 않고 백그라운드 헤드리스 모드로만 파일/검색/Git/PDF/편집 도구를 쓰려면 `--headless` 인자를 전달합니다.
```json
{
  "mcpServers": {
    "mdx": {
      "command": "/opt/mdx/mdx-mcp",
      "args": ["--headless"]
    }
  }
}
```

---

## 2. 동작 옵션 (`config.toml` 또는 설정 창)

| 설정 키 | 기본값 | 설명 |
|---|---|---|
| `mcp_auto_launch` | `true` | 에디터가 꺼져 있을 때 MCP 요청이 오면 `mdx` 를 자동 실행 (실패 시 `--headless-mcp` 폴백) |
| `mcp_confirm_destructive` | `true` | `file.save`, `git.discard`, `git.push` 등 파괴적 커맨드 실행 전 에디터 화면에 확인 대화상자 표시 |

---

## 3. 제공되는 리소스 (`resources/list`, `resources/read`)

- `mdx://workspace/info` : 열린 작업 폴더 경로, 활성 탭 ID, 열려 있는 모든 탭 메타데이터(JSON)
- `mdx://tab/{id}` : 해당 탭의 현재 버퍼 본문 (대용량 파일은 메모리 보호를 위해 최대 2MB 까지 읽음)

---

## 4. 노출되는 MCP 도구 목록 (`tools/list`)

에디터의 `CommandRegistry` 에서 `expose_to_mcp = true` 인 모든 커맨드가 자동으로 등록됩니다 (`id` 의 `.` 은 `_` 로 치환됨):

- **파일**: `file_new`, `file_open`, `file_openFolder`, `file_save`, `file_saveAs`, `file_reopenWithEncoding`, `file_saveWithEncoding`, `file_convertLineEnding`, `file_close`, `file_info`
- **편집/검색/공백**: `edit_undo`, `edit_redo`, `edit_selectAll`, `edit_find`, `edit_replace`, `edit_findInFiles`, `edit_gotoLine`, `edit_trimLineEnds`, `edit_trimDocument`, `edit_trimTrailingWhitespace`, `edit_normalizeWhitespace`, `edit_getText`, `edit_replaceRange`, `edit_getSelection`, `edit_columnSelect` (수직 블록 선택: 이후 범위 없는 `edit_replaceRange` 가 블록의 모든 줄에 적용되고 `edit_getSelection` 이 블록 글자·범위를 반환)
- **보기/작업 공간/Markdown/인쇄**: `view_toggleTheme`, `view_setTheme` (인자 `theme`: `system`/`light`/`dark` 또는 확장 테마 ID·이름), `view_listThemes`, `view_setLanguage`, `view_toggleSidebar`, `view_settings`, `app_showLicenseNotices` (MDX·써드파티 라이선스 고지 팝업), `workbench_listTabs`, `workbench_activateTab`, `markdown_toggleMode`, `markdown_setMode`, `markdown_print`, `markdown_exportPdf`
- **기본 프로그램 등록** (사용자 파일 연결 설정을 바꿉니다): `app_fileAssociationStatus`, `app_registerFileAssociation`, `app_unregisterFileAssociation` (인자 `language`), Windows 는 `app_registerMdAssociation`, `app_unregisterMdAssociation` 도 제공
- **Git**: `git_status`, `git_stage`, `git_stageAll`, `git_unstage`, `git_unstageAll`, `git_discard`, `git_commit`, `git_diff`, `git_stageHunk`, `git_revertHunk`, `git_checkout`, `git_createBranch`, `git_renameBranch`, `git_deleteBranch`, `git_fetch`, `git_pull`, `git_push`, `git_sync`, `git_stash`, `git_stashApply`, `git_stashPop`, `git_stashDrop`, `git_log`, `git_fileHistory`, `git_compareCommit`, `git_blame`, `git_resolveConflict`, `git_init`, `git_clone`
- **AI Agent** (번들 플러그인이 켜져 있을 때): `mdx_ai-agent_ask` (프롬프트 보내기, 외부 전송·비용이 발생하므로 확인 대화상자를 거침), `mdx_ai-agent_conversation` (진행 상태와 대화 조회), `mdx_ai-agent_stop`, `mdx_ai-agent_newConversation`, `mdx_ai-agent_providers` (API 키는 포함하지 않음). 권한이 수동이면 민감한 작업은 에디터 화면에서 승인해야 합니다.
- **네이티브 테마 예제** (번들 플러그인이 켜져 있을 때): `mdx_example-themes_applyBeige`, `mdx_example-themes_applyRed`, `mdx_example-themes_list`
- **확장 기능**: 활성화된 확장이 등록한 `ext_<id>_<cmd>` 커맨드도 자동 포함
