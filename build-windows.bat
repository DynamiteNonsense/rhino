@echo off
chcp 65001 >nul
rem Собирает rhino.exe и rhino-mcp.exe. Запускайте двойным кликом из папки движка.
cd /d "%~dp0"

where cargo >nul 2>nul
if errorlevel 1 (
    echo Rust не найден.
    echo.
    echo Сейчас попробую поставить его через winget. Понадобятся:
    echo   1. Rust ^(rustup^)
    echo   2. Visual Studio Build Tools с компонентом "Разработка классических приложений на C++"
    echo.
    pause
    winget install --id Rustlang.Rustup -e
    winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--quiet --wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
    echo.
    echo Готово. Закройте это окно и запустите build-windows.bat ещё раз,
    echo чтобы система увидела новый cargo.
    pause
    exit /b
)

echo Собираю. Первый раз это займёт несколько минут...
cargo build --release -p rhino_editor -p rhino_mcp
if errorlevel 1 (
    echo.
    echo Сборка не прошла. Скопируйте текст ошибок выше и пришлите его.
    pause
    exit /b 1
)

copy /y target\release\rhino.exe . >nul
copy /y target\release\rhino-mcp.exe . >nul
echo.
echo Готово: rhino.exe и rhino-mcp.exe лежат в этой папке.
echo Запускаю редактор...
start "" rhino.exe
