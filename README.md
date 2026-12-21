测试编译 , 产物更新./dist/aola-wx/
.\src\tools\build.ps1 -Action test
.\src\tools\build.ps1 -Component optimization -Action wx-build -WxTools -OutputDirectory .\dist\aola-wx

周更新avm更新
.\src\tools\sync-weekly-swfs.ps1 -DryRun -DataDirectory .\dist\aola-wx\aola-data

.\src\tools\sync-weekly-swfs.ps1 -DataDirectory .\dist\aola-wx\aola-data
