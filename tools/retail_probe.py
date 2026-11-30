"""Probe the retail game's window on the EmberGhost desktop.
usage: retail_probe.py list | shot <out.bmp> | key <vk> [hold_ms]   (run with python -I)
Lists top-level windows of the ghost desktop; 'shot' tries PrintWindow(PW_RENDERFULLCONTENT);
'key' posts WM_KEYDOWN/WM_KEYUP to the largest window."""
import ctypes, ctypes.wintypes as W, sys, time
u=ctypes.WinDLL('user32',use_last_error=True); g=ctypes.WinDLL('gdi32')
u.OpenDesktopW.restype=W.HANDLE
WNDENUM=ctypes.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)
def windows():
    d=u.OpenDesktopW('EmberGhost',0,False,0x40|0x1|0x2|0x80)
    out=[]
    @WNDENUM
    def cb(h,_):
        t=ctypes.create_unicode_buffer(256); c=ctypes.create_unicode_buffer(256)
        u.GetWindowTextW(h,t,256); u.GetClassNameW(h,c,256)
        r=W.RECT(); u.GetWindowRect(h,ctypes.byref(r)); pid=W.DWORD(); u.GetWindowThreadProcessId(h,ctypes.byref(pid))
        out.append((h,pid.value,c.value,t.value,r.right-r.left,r.bottom-r.top,bool(u.IsWindowVisible(h)))); return True
    u.EnumDesktopWindows(d,cb,0); return out
ws=windows(); cmd=sys.argv[1] if len(sys.argv)>1 else 'list'
gw=[w for w in ws if w[2]=='PhyreFrameworkClass'] or ws
big=max(gw,key=lambda w:w[4]*w[5],default=None)
if cmd=='list':
    for w in ws: print(hex(w[0]),*w[1:])
elif cmd=='shot' and big:
    h,_,_,_,wd,ht,_=big
    dc=u.GetDC(None); mdc=g.CreateCompatibleDC(dc); bm=g.CreateCompatibleBitmap(dc,wd,ht); g.SelectObject(mdc,bm)
    ok=u.PrintWindow(h,mdc,int(sys.argv[3]) if len(sys.argv)>3 else 2)
    class BI(ctypes.Structure): _fields_=[('s',W.DWORD),('w',W.LONG),('h',W.LONG),('p',W.WORD),('b',W.WORD),('c',W.DWORD),('i',W.DWORD),('x',W.LONG),('y',W.LONG),('u',W.DWORD),('m',W.DWORD)]
    bi=BI(40,wd,-ht,1,32,0,0,0,0,0,0); buf=ctypes.create_string_buffer(wd*ht*4)
    g.GetDIBits(mdc,bm,0,ht,buf,ctypes.byref(bi),0)
    raw=bytes(buf); nz=sum(1 for i in range(0,len(raw),4*997) if raw[i:i+3]!=b'\0\0\0')
    open(sys.argv[2],'wb').write(b'BM'+(54+len(raw)).to_bytes(4,'little')+b'\0\0\0\0'+(54).to_bytes(4,'little')+(40).to_bytes(4,'little')+wd.to_bytes(4,'little')+(-ht&0xffffffff).to_bytes(4,'little')+b'\1\0\x20\0'+b'\0'*24+raw)
    print('PrintWindow ok=%s size=%dx%d nonblack_samples=%d'%(ok,wd,ht,nz))
elif cmd=='key' and big:
    vk=int(sys.argv[2],0); hold=int(sys.argv[3]) if len(sys.argv)>3 else 80
    sc=u.MapVirtualKeyW(vk,0)
    u.PostMessageW(big[0],0x100,vk,1|(sc<<16)); time.sleep(hold/1000); u.PostMessageW(big[0],0x101,vk,1|(sc<<16)|(3<<30)); print('posted',hex(vk))
if cmd=='read':   # read <va hex> <len>: bytes at guest VA (module base + va - 0x120000) of the game process
    import subprocess
    pid=big[1]; k=ctypes.WinDLL('kernel32',use_last_error=True); k.OpenProcess.restype=W.HANDLE
    base=int(subprocess.check_output(['powershell','-NoProfile','-Command','(Get-Process -Id %d).MainModule.BaseAddress.ToInt64()'%pid]).strip())
    va=int(sys.argv[2],16); n=int(sys.argv[3]); h=k.OpenProcess(0x10,False,pid); b=ctypes.create_string_buffer(n); got=ctypes.c_size_t()
    ok=k.ReadProcessMemory(h,ctypes.c_void_p(base+va-0x120000),b,n,ctypes.byref(got)); print('base=%x ok=%s %s'%(base,ok,b.raw[:got.value].hex()))
if cmd=='activate' and big:
    h=big[0]; u.PostMessageW(h,0x1C,1,0); u.PostMessageW(h,0x6,1,0); u.PostMessageW(h,0x7,0,0); u.PostMessageW(h,0x86,1,0); print('activated')
