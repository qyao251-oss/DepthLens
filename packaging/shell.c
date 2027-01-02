// DepthLens RC desktop integration. GPL-3.0-or-later.
#define COBJMACROS
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <shlobj.h>
#include <shobjidl.h>
#include <wchar.h>

int prompt(void) {
    return MessageBoxW(NULL,L"安装 DepthLens 完整工作台 RC2并在桌面创建快捷方式？\n\n仅安装到当前用户的本地应用目录。完成后将启动工作台，读取公开行情。离线演示单独标注为模拟数据。行情可用性取决于所在地和服务授权。\n\n无需管理员权限，软件包含 GPL 许可和对应源码。",
        L"DepthLens   ·   Windows x64   ·   RC2", MB_OKCANCEL|MB_SETFOREGROUND|MB_ICONINFORMATION)==IDOK;
}
void notice(const WCHAR* text) {
    MessageBoxW(NULL,text,L"DepthLens   ·   安装提示",MB_OK|MB_ICONWARNING|MB_SETFOREGROUND);
}
int shortcut(const WCHAR* exe,const WCHAR* dir) {
    WCHAR desktop[MAX_PATH], path[MAX_PATH];
    if (FAILED(SHGetFolderPathW(NULL,CSIDL_DESKTOPDIRECTORY,NULL,SHGFP_TYPE_CURRENT,desktop)))return 0;
    if (FAILED(CoInitializeEx(NULL,COINIT_APARTMENTTHREADED)))return 0;
    IShellLinkW *link=NULL;
    IPersistFile *file=NULL;
    int ok=0;
    for(int i=1;i<=50;i++){
        int n=i==1?_snwprintf(path,MAX_PATH,L"%ls\\DepthLens 完整工作台 RC2.lnk",desktop)
                  :_snwprintf(path,MAX_PATH,L"%ls\\DepthLens 完整工作台 RC2 (%d).lnk",desktop,i);
        if(n<0||n>=MAX_PATH)break;
        if(FAILED(CoCreateInstance(&CLSID_ShellLink,NULL,CLSCTX_INPROC_SERVER,&IID_IShellLinkW,(void**)&link)))break;
        if(FAILED(IShellLinkW_QueryInterface(link,&IID_IPersistFile,(void**)&file))){IShellLinkW_Release(link);break;}
        int exists=GetFileAttributesW(path)!=INVALID_FILE_ATTRIBUTES;
        if(exists){
            WCHAR prev[MAX_PATH]={0},args[1024]={0};
            ok=SUCCEEDED(IPersistFile_Load(file,path,STGM_READ)) &&
               IShellLinkW_GetPath(link,prev,MAX_PATH,NULL,SLGP_RAWPATH)==S_OK && !_wcsicmp(exe,prev) &&
               SUCCEEDED(IShellLinkW_GetArguments(link,args,1024)) && !args[0];
        }else if(GetLastError()==ERROR_FILE_NOT_FOUND){
            ok=SUCCEEDED(IShellLinkW_SetPath(link,exe)) &&
               SUCCEEDED(IShellLinkW_SetWorkingDirectory(link,dir)) &&
               SUCCEEDED(IShellLinkW_SetIconLocation(link,exe,0)) &&
               SUCCEEDED(IShellLinkW_SetDescription(link,L"DepthLens 订单流与行情工作台")) &&
               SUCCEEDED(IPersistFile_Save(file,path,TRUE));
        }
        IPersistFile_Release(file);
        IShellLinkW_Release(link);
        if(ok||!exists)break;
    }
    CoUninitialize();
    return ok;
}
