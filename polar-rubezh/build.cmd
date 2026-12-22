@echo off
cd /d "%~dp0"
"%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /optimize+ /codepage:65001 /r:System.Web.Extensions.dll /resource:client.html,client.html /out:PolarRubezh.exe server.cs
