@echo off
rem Auditoria completa de GugolPi en Windows. Comprueba, compila y ejecuta todo y deja un
rem .tar.gz con los resultados en audit-results\. Opciones: audit.cmd --help
setlocal
cd /d "%~dp0"
set "PATH=%PATH%;%USERPROFILE%\.cargo\bin"
where cargo >nul 2>nul
if errorlevel 1 (
    echo No se encuentra cargo. Instala Rust desde https://rustup.rs y vuelve a lanzar audit.cmd
    exit /b 1
)
cargo run --quiet --package xtask -- audit %*
exit /b %errorlevel%
