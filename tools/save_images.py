"""Inflate save images from a RECOMP_CRYPT_DUMP folder.

usage: save_images.py <dump dir> <out dir>

Loading the save list decrypts every save in turn, in 1,000-byte blocks
(crypt-<n>-dec-<len>.bin). Each save is one zlib stream; a new stream starts
at a block beginning with 78 da once the previous one has ended. Writes
img-NN.bin in stream order and prints each stream's first block and size.
Match streams to files by ciphertext size (file size - 12).
"""
import os,sys,zlib,re
d=sys.argv[1]; out=sys.argv[2]
fs=sorted(os.listdir(d), key=lambda f:int(f.split('-')[1]))
# group: a stream starts at a block whose data starts with 78 da
streams=[]; cur=None
for f in fs:
    b=open(os.path.join(d,f),'rb').read()
    if b[:2]==b'\x78\xda' and (cur is None or cur['done']):
        cur={'obj':zlib.decompressobj(),'data':b'','done':False,'first':f}; streams.append(cur)
    if cur is None or cur['done']: continue
    try:
        cur['data']+=cur['obj'].decompress(b)
        if cur['obj'].eof: cur['done']=True
    except Exception as e:
        cur['done']=True; cur['err']=str(e)
for i,s in enumerate(streams):
    print(i,s['first'],len(s['data']),s.get('err',''))
    open(os.path.join(out,'img-%02d.bin'%i),'wb').write(s['data'])
