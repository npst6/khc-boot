@echo off
title KHC-WinPE Builder (Pro + Lite 2GB USB)
echo Dang yeu cau quyen Administrator de dung KHC-WinPE-Pro.iso va KHC-WinPE-Lite.iso...
powershell -NoProfile -Command "Start-Process powershell -Verb RunAs -ArgumentList '-NoExit -ExecutionPolicy Bypass -Command \"& D:\Dev-Data\repos\khc-techkit\winpe\build-winpe-usb.ps1; & D:\Dev-Data\repos\khc-techkit\winpe\build-winpe-usb.ps1 -LiteMode -OutIso D:\04_Cai-Dat\01_OS-ISO\Boot_Rescue\KHC-WinPE-Lite.iso\"'"
