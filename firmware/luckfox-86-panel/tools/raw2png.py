#!/usr/bin/env python3
"""Đổi ảnh thô BGRA/BGRX 32 bit (framebuffer /dev/fb0 của bo, hoặc ảnh chụp từ bản sim) sang PNG.
Không cần Pillow.  Dùng: raw2png.py in.raw out.png [rộng=720] [cao=720] [stride_byte=rộng*4]"""
import struct, sys, zlib

def main():
    src, dst = sys.argv[1], sys.argv[2]
    w = int(sys.argv[3]) if len(sys.argv) > 3 else 720
    h = int(sys.argv[4]) if len(sys.argv) > 4 else 720
    stride = int(sys.argv[5]) if len(sys.argv) > 5 else w * 4
    data = open(src, "rb").read()
    rows = bytearray()
    for y in range(h):
        line = data[y * stride: y * stride + w * 4]
        rgb = bytearray(w * 3)
        rgb[0::3] = line[2::4]; rgb[1::3] = line[1::4]; rgb[2::3] = line[0::4]
        rows += b"\x00" + rgb
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(bytes(rows), 6)) + chunk(b"IEND", b"")
    open(dst, "wb").write(png)

if __name__ == "__main__":
    main()
