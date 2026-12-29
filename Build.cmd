@echo off
setlocal EnableExtensions
chcp 65001 >nul
title ShellMind Build
pushd "%~dp0" || exit /b 1
call :build
set "result=%errorlevel%"
if not "%result%"=="0" echo [失败] 构建已停止，请查看上方错误。若程序正在运行，请先退出 ShellMind。
popd
if /i not "%~1"=="--no-pause" pause
exit /b %result%

:build
echo [1/3] 检查构建工具和前端依赖
for %%T in (node.exe npm.cmd cargo.exe) do (
    where.exe /q %%T
    if errorlevel 1 (
        echo 找不到 %%T，请按 README.md 安装工具并检查 PATH。
        exit /b 1
    )
)
set "CARGO_TARGET_DIR=%CD%\target"
set "app=%CARGO_TARGET_DIR%\release\ShellMind.exe"
call npm.cmd --prefix frontend ls --depth=0 --include=dev >nul 2>&1
if errorlevel 1 goto install
node -e "const a=require('./frontend/package-lock.json').packages,b=require('./frontend/node_modules/.package-lock.json').packages;process.exit(Object.keys(a).some(k=>k && !a[k].optional && a[k].version!==b[k]?.version)?1:0)" 2>nul
if not errorlevel 1 goto frontend

:install
echo 正在按 package-lock.json 安装依赖...
call npm.cmd --prefix frontend ci --include=dev --prefer-offline --no-audit --no-fund
if errorlevel 1 exit /b 1

:frontend
echo [2/3] 构建前端
call npm.cmd --prefix frontend run build
if errorlevel 1 exit /b 1

echo [3/3] 编译 Windows 发布版
cargo.exe build --release --locked --features custom-protocol
if errorlevel 1 exit /b 1
if not exist "%app%" (
    echo 未找到 "%app%"
    exit /b 1
)
echo [成功] "%app%"
exit /b 0
