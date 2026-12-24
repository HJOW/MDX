@echo off
setlocal EnableExtensions EnableDelayedExpansion
for /f "tokens=2 delims=:." %%c in ('chcp') do set "OLD_CP=%%c"
set "OLD_CP=%OLD_CP: =%"
chcp 65001 >nul
rem ==========================================================================
rem  MDX 배포판 생성 스크립트 (Windows)
rem
rem  사용법:  scripts\dist.bat [x64 또는 arm64]
rem    인자 생략 시 현재 PC 의 아키텍처로 생성한다.
rem    x64   : Windows x86-64 PC 에서만 생성 (AGENTS.md 세부 기능 12)
rem    arm64 : Windows x86-64 / ARM64 PC 에서 생성
rem            x86-64 PC 에서는 Visual Studio 의 "C++ ARM64 빌드 도구" 구성 요소가 필요하다.
rem
rem  결과물:  dist\mdx-<버전>-windows-x86_64.zip
rem           dist\mdx-<버전>-windows-arm64.zip
rem
rem  주의: 이 파일은 CRLF 줄바꿈 + UTF-8 로 저장해야 한다. (.gitattributes 에 지정됨)
rem        한글 출력을 위해 위에서 코드 페이지를 65001(UTF-8)로 바꾸고, 끝날 때 원래대로 되돌린다.
rem        코드 페이지 변경 전 줄(1~5행)에는 ASCII 문자만 써야 한다.
rem ==========================================================================

pushd "%~dp0.."
set "EXIT_CODE=0"

rem --- 호스트 아키텍처 판정 (32비트 cmd 에서 실행되면 PROCESSOR_ARCHITEW6432 가 실제 값) ---
set "HOST_ARCH=%PROCESSOR_ARCHITECTURE%"
if defined PROCESSOR_ARCHITEW6432 set "HOST_ARCH=%PROCESSOR_ARCHITEW6432%"

rem --- 대상 결정 ---
set "TARGET=%~1"
if "%TARGET%"=="" (
    if /i "%HOST_ARCH%"=="ARM64" (set "TARGET=arm64") else (set "TARGET=x64")
)

if /i "%TARGET%"=="x64" (
    if /i not "%HOST_ARCH%"=="AMD64" (
        echo [오류] x64 배포판은 Windows x86-64 PC 에서만 생성합니다. ^(현재: %HOST_ARCH%^)
        set "EXIT_CODE=1"
        goto :finish
    )
    set "TRIPLE=x86_64-pc-windows-msvc"
    set "PLATFORM=windows-x86_64"
) else if /i "%TARGET%"=="arm64" (
    if /i not "%HOST_ARCH%"=="AMD64" if /i not "%HOST_ARCH%"=="ARM64" (
        echo [오류] arm64 배포판은 Windows x86-64 또는 ARM64 PC 에서만 생성합니다. ^(현재: %HOST_ARCH%^)
        set "EXIT_CODE=1"
        goto :finish
    )
    set "TRIPLE=aarch64-pc-windows-msvc"
    set "PLATFORM=windows-arm64"
) else (
    echo 사용법: scripts\dist.bat [x64 또는 arm64]
    set "EXIT_CODE=1"
    goto :finish
)

rem --- 도구 확인 ---
where cargo >nul 2>nul
if errorlevel 1 (
    echo [오류] cargo 를 찾을 수 없습니다. https://rustup.rs 에서 Rust 를 설치하세요.
    set "EXIT_CODE=1"
    goto :finish
)

rem --- 대상 타깃 표준 라이브러리 설치 (rustup 이 있을 때만) ---
where rustup >nul 2>nul
if not errorlevel 1 rustup target add %TRIPLE%

rem --- 빌드 (실행 파일 mdx.exe, mdx-mcp.exe + 주 구현 동적 라이브러리 mdx_app.dll + 번들 플러그인 mdx_ai_agent.dll, mdx_example_themes.dll) ---
echo [빌드] %TRIPLE% / profile dist
cargo build --profile dist --target %TRIPLE% -p mdx-launcher -p mdx-app -p mdx-mcp -p mdx-ai-agent -p mdx-example-themes
if errorlevel 1 (
    echo [오류] 빌드에 실패했습니다.
    if /i "%TARGET%"=="arm64" if /i "%HOST_ARCH%"=="AMD64" echo        x86-64 PC 에서 ARM64 빌드 시 Visual Studio Installer 에서 C++ ARM64 빌드 도구를 설치했는지 확인하세요.
    set "EXIT_CODE=1"
    goto :finish
)

rem --- 버전 읽기: cargo pkgid 출력의 '#' 뒤 (형식에 따라 '@' 뒤) ---
for /f "delims=" %%i in ('cargo pkgid -p mdx-launcher') do set "PKGID=%%i"
set "VERSION=!PKGID:*#=!"
if not "!VERSION:@=!"=="!VERSION!" set "VERSION=!VERSION:*@=!"

set "NAME=mdx-!VERSION!-%PLATFORM%"
set "OUT_DIR=target\%TRIPLE%\dist"
set "STAGE=dist\!NAME!"

rem --- 배포 폴더 구성 ---
if exist "!STAGE!" rmdir /s /q "!STAGE!"
if exist "dist\!NAME!.zip" del /q "dist\!NAME!.zip"
mkdir "!STAGE!"
rem 실행 파일 및 동일 경로 동적 라이브러리 복사 (하나라도 없으면 실패)
for %%b in (mdx.exe mdx_app.dll mdx-mcp.exe) do (
    copy /y "%OUT_DIR%\%%b" "!STAGE!\" >nul
    if errorlevel 1 (
        echo [오류] %OUT_DIR%\%%b 를 찾을 수 없습니다.
        set "EXIT_CODE=1"
        goto :finish
    )
)
rem 문서/라이선스 파일 복사 (있는 것만)
for %%f in (README.md LICENSE LICENSE.txt THIRD_PARTY_NOTICES.md) do (
    if exist "%%f" copy /y "%%f" "!STAGE!\" >nul
)
rem 기본 제공 확장 및 안내 문서 복사
if exist extensions xcopy /e /i /q /y extensions "!STAGE!\extensions" >nul
rem 번들 플러그인 라이브러리는 매니페스트와 같은 폴더에 둔다 (폴더를 지우면 해당 기능만 사라짐)
copy /y "%OUT_DIR%\mdx_ai_agent.dll" "!STAGE!\extensions\ai-agent\" >nul
if errorlevel 1 (
    echo [오류] %OUT_DIR%\mdx_ai_agent.dll 을 번들에 넣지 못했습니다.
    set "EXIT_CODE=1"
    goto :finish
)
copy /y "%OUT_DIR%\mdx_example_themes.dll" "!STAGE!\extensions\example-themes\" >nul
if errorlevel 1 (
    echo [오류] %OUT_DIR%\mdx_example_themes.dll 을 번들에 넣지 못했습니다.
    set "EXIT_CODE=1"
    goto :finish
)
if exist docs xcopy /e /i /q /y docs "!STAGE!\docs" >nul

rem --- 압축 (Windows 10 1803 이상 기본 포함 bsdtar 사용, 없으면 PowerShell) ---
set "BSDTAR=%SystemRoot%\System32\tar.exe"
if exist "%BSDTAR%" (
    "%BSDTAR%" -a -c -f "dist\!NAME!.zip" -C dist "!NAME!"
) else (
    powershell -NoProfile -Command "Compress-Archive -Path 'dist\!NAME!' -DestinationPath 'dist\!NAME!.zip' -Force"
)
if errorlevel 1 (
    echo [오류] 압축에 실패했습니다.
    set "EXIT_CODE=1"
    goto :finish
)

echo [완료] dist\!NAME!.zip

:finish
popd
chcp %OLD_CP% >nul
endlocal & exit /b %EXIT_CODE%
