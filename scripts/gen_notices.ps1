# Cargo 메타데이터에서 THIRD_PARTY_NOTICES.md 를 자동 생성하는 스크립트 (PLAN.md 11.5)
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

$meta = cargo metadata --format-version 1 | ConvertFrom-Json
$pkgs = $meta.packages | Where-Object { $_.source -ne $null } | Sort-Object name, version -Unique

$sb = [System.Text.StringBuilder]::new()
[void]$sb.AppendLine("# 제3자 고지 (Third-Party Notices)")
[void]$sb.AppendLine("")
[void]$sb.AppendLine("MDX 는 아래 오픈소스 프로젝트의 코드 일부를 참고·이식하거나 Rust 크레이트 의존성으로 사용합니다.")
[void]$sb.AppendLine("이 문서는 `scripts/gen_notices.ps1` (`cargo metadata`) 로 자동 생성되었습니다.")
[void]$sb.AppendLine("")
[void]$sb.AppendLine("---")
[void]$sb.AppendLine("")
[void]$sb.AppendLine("## Visual Studio Code (코드 참고/이식)")
[void]$sb.AppendLine("")
[void]$sb.AppendLine("- 출처: https://github.com/microsoft/vscode")
[void]$sb.AppendLine('- 사용 부분: `extensions/git/src/git.ts` (`GitStatusParser`), `extensions/git/src/repository.ts` (상태 분류), `extensions/git/src/api/git.d.ts` (`Status`) -> `crates/mdx-git/src/status.rs`')
[void]$sb.AppendLine("")
[void]$sb.AppendLine('```text')
[void]$sb.AppendLine("MIT License")
[void]$sb.AppendLine("")
[void]$sb.AppendLine("Copyright (c) 2015 - present Microsoft Corporation")
[void]$sb.AppendLine("")
[void]$sb.AppendLine('Permission is hereby granted, free of charge, to any person obtaining a copy')
[void]$sb.AppendLine('of this software and associated documentation files (the "Software"), to deal')
[void]$sb.AppendLine('in the Software without restriction, including without limitation the rights')
[void]$sb.AppendLine('to use, copy, modify, merge, publish, distribute, sublicense, and/or sell')
[void]$sb.AppendLine('copies of the Software, and to permit persons to whom the Software is')
[void]$sb.AppendLine('furnished to do so, subject to the following conditions:')
[void]$sb.AppendLine("")
[void]$sb.AppendLine('The above copyright notice and this permission notice shall be included in all')
[void]$sb.AppendLine('copies or substantial portions of the Software.')
[void]$sb.AppendLine("")
[void]$sb.AppendLine('THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR')
[void]$sb.AppendLine('IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,')
[void]$sb.AppendLine('FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE')
[void]$sb.AppendLine('AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER')
[void]$sb.AppendLine('LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,')
[void]$sb.AppendLine('OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE')
[void]$sb.AppendLine('SOFTWARE.')
[void]$sb.AppendLine('```')
[void]$sb.AppendLine("")
[void]$sb.AppendLine("---")
[void]$sb.AppendLine("")
[void]$sb.AppendLine("## Rust 크레이트 의존성 ($($pkgs.Count)개)")
[void]$sb.AppendLine("")
[void]$sb.AppendLine("| 크레이트 | 버전 | 라이선스 | 저장소 |")
[void]$sb.AppendLine("|---|---|---|---|")
foreach ($p in $pkgs) {
    $lic = if ($p.license) { $p.license } else { "라이선스 파일 참고" }
    $repo = if ($p.repository) { $p.repository } else { "-" }
    [void]$sb.AppendLine("| ``$($p.name)`` | $($p.version) | $lic | $repo |")
}

[System.IO.File]::WriteAllText((Join-Path (Get-Location) "THIRD_PARTY_NOTICES.md"), $sb.ToString(), [System.Text.UTF8Encoding]::new($false))
Write-Host "Generated THIRD_PARTY_NOTICES.md ($($pkgs.Count) crates)"
