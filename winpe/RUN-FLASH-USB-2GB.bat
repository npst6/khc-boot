@echo off
powershell -NoProfile -Command "Start-Process powershell -Verb RunAs -ArgumentList '-NoExit','-ExecutionPolicy','Bypass','-File','D:\Dev-Data\repos\khc-techkit\winpe\flash-usb-2gb.ps1'"
