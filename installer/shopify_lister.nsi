; Shopify 單品上架助手 — Windows 11 安裝程式（NSIS 3，WSL 端以 makensis 建置；見 installer/build.sh）
; 使用者裁示（2026-12-03）：只裝給自己（%LOCALAPPDATA%\ShopifyLister，不需管理員）；
; 第一次安裝時從舊資料夾 %USERPROFILE%\shopify_lister 搬 products.db 與 image_cache；不放 Chrome 捷徑。
; 程式在工作目錄讀寫 products.db、image_cache\、shopify_csv_exports\，捷徑的「開始位置」設成安裝資料夾。
; v0.9.0 起介面是 Tauri 2（前端打包在 exe 裡）：Windows 端需要 WebView2 runtime，
; Windows 11 內建；安裝程式不附 WebView2，缺了程式開不起來（要先裝 Microsoft Edge WebView2 Runtime）。

Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !error "請由 installer/build.sh 傳入 -DVERSION=<版本>"
!endif
!ifndef EXE_PATH
  !error "請由 installer/build.sh 傳入 -DEXE_PATH=<Windows exe 路徑>"
!endif
!ifndef FONTS_DIR
  !error "請由 installer/build.sh 傳入 -DFONTS_DIR=<字型資料夾>"
!endif
!ifndef LAMA_DIR
  !error "請由 installer/build.sh 傳入 -DLAMA_DIR=<修補模型資料夾>"
!endif
!ifndef OUT_FILE
  !error "請由 installer/build.sh 傳入 -DOUT_FILE=<輸出檔>"
!endif

!define APP_NAME "Shopify 單品上架助手"
!define APP_ID "ShopifyLister"
!define EXE_NAME "shopify_lister.exe"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}"
!define OLD_DIR "$PROFILE\shopify_lister"

Name "${APP_NAME}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\${APP_ID}"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1028 "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=1028 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1028 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1028 "FileDescription" "${APP_NAME} 安裝程式"
VIAddVersionKey /LANG=1028 "LegalCopyright" "個人自用"

!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE_NAME}"
!define MUI_FINISHPAGE_RUN_TEXT "立即開啟 ${APP_NAME}"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "TradChinese"

; 第一次安裝（安裝資料夾還沒有 products.db）才從舊資料夾複製；舊資料夾保留不動，重裝不覆蓋資料
Function MigrateOldData
  IfFileExists "$INSTDIR\products.db" done
  IfFileExists "${OLD_DIR}\products.db" 0 done
  DetailPrint "從 ${OLD_DIR} 複製舊資料（舊資料夾保留不動）"
  CopyFiles /SILENT "${OLD_DIR}\products.db" "$INSTDIR"
  IfFileExists "${OLD_DIR}\image_cache\*.*" 0 store
  CreateDirectory "$INSTDIR\image_cache"
  CopyFiles /SILENT "${OLD_DIR}\image_cache\*.*" "$INSTDIR\image_cache"
  store:
  ; image_store\<ASIN>\ 是原圖／換字圖／上傳圖，有子資料夾，CopyFiles 不遞迴，改用 xcopy
  IfFileExists "${OLD_DIR}\image_store\*.*" 0 done
  DetailPrint "從 ${OLD_DIR} 複製 image_store（舊資料夾保留不動）"
  ExecWait 'xcopy /E /I /Y /Q "${OLD_DIR}\image_store" "$INSTDIR\image_store"'
  done:
FunctionEnd

; 執行中的程式會鎖住 exe：請使用者先關閉，不強制結束（避免資料庫寫到一半）
Function CheckNotRunning
  retry:
  ClearErrors
  FileOpen $0 "$INSTDIR\${EXE_NAME}" a
  IfErrors 0 closeit
  IfFileExists "$INSTDIR\${EXE_NAME}" 0 ok
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP_NAME} 正在執行，請先關閉它再按「重試」。" IDRETRY retry
  Abort
  closeit:
  FileClose $0
  ok:
FunctionEnd

Section "安裝"
  SetOutPath "$INSTDIR"
  Call CheckNotRunning
  File "/oname=${EXE_NAME}" "${EXE_PATH}"
  ; P6b 圖片換字用的字型（Noto Sans/Serif TC，SIL OFL 1.1，授權檔一併附上）
  SetOutPath "$INSTDIR\assets\fonts"
  File "${FONTS_DIR}/NotoSansTC-Regular.otf"
  File "${FONTS_DIR}/NotoSansTC-Bold.otf"
  File "${FONTS_DIR}/NotoSansTC-Light.otf"
  File "${FONTS_DIR}/NotoSerifTC-Regular.otf"
  File "${FONTS_DIR}/NotoSerifTC-Bold.otf"
  File "${FONTS_DIR}/LICENSE"
  ; x-post 裁示 60 照片大字修補：LaMa 模型（Apache-2.0）與 ONNX Runtime 1.32（MIT），授權檔一併附上
  SetOutPath "$INSTDIR\assets\lama"
  File "${LAMA_DIR}/lama_fp32.onnx"
  File "${LAMA_DIR}/onnxruntime.dll"
  File "${LAMA_DIR}/MODEL-LICENSE.txt"
  File "${LAMA_DIR}/ONNXRUNTIME-LICENSE.txt"
  File "${LAMA_DIR}/ThirdPartyNotices.txt"
  SetOutPath "$INSTDIR"
  Call MigrateOldData

  ; SetOutPath 決定捷徑的「開始位置」：程式的資料檔都相對於這裡
  SetOutPath "$INSTDIR"
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${EXE_NAME}"
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${EXE_NAME}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\解除安裝.lnk" "$INSTDIR\uninstall.exe"

  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${EXE_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

; 解除安裝只移除程式與捷徑；products.db、image_cache\、shopify_csv_exports\ 是使用者資料，保留
Section "Uninstall"
  Delete "$INSTDIR\${EXE_NAME}"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$INSTDIR\assets\fonts\*.otf"
  Delete "$INSTDIR\assets\fonts\LICENSE"
  RMDir "$INSTDIR\assets\fonts"
  Delete "$INSTDIR\assets\lama\lama_fp32.onnx"
  Delete "$INSTDIR\assets\lama\onnxruntime.dll"
  Delete "$INSTDIR\assets\lama\*.txt"
  RMDir "$INSTDIR\assets\lama"
  RMDir "$INSTDIR\assets"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\解除安裝.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  RMDir "$INSTDIR" ; 只在資料夾已空時才會刪除
  DeleteRegKey HKCU "${UNINST_KEY}"
  DetailPrint "資料（products.db、image_cache、shopify_csv_exports）保留在 $INSTDIR"
SectionEnd
