package io.github.ajdailey.qlogg.dist.dmg;

import java.io.IOException;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Base64;
import java.util.zip.CRC32;
import java.util.zip.Deflater;

/**
 * Writes a flattened UDIF image of a raw device image: chunks of 512 sectors, each zlib-compressed
 * or, where zlib does not make it smaller, stored raw; one {@code blkx} table for the whole device
 * in the XML property list; and the {@code koly} trailer, with CRC-32 checksums of the device data,
 * the data fork and the {@code blkx} checksums. Keep the chunk size and the raw fallback: with 1
 * MiB chunks always zlib-compressed, {@code macos-15-intel} failed reads of a 19 MB incompressible
 * file with error 1000 while {@code hdiutil verify} passed (measured; which of the two changes
 * fixed it is not isolated).
 */
final class Udif {
  static final int SECTOR = 512;
  static final int CHUNK = 512 * SECTOR;
  static final int RAW = 0x00000001;
  static final int ZLIB = 0x80000005;
  static final int TERMINATOR = 0xFFFFFFFF;
  static final int CRC32_TYPE = 2;
  static final int ENTIRE_DEVICE = 0xFFFFFFFE;
  static final int PARTITION_IMAGE = 2;
  static final int TABLE_HEADER = 204;
  static final int CHUNK_ENTRY = 40;

  private Udif() {}

  /** Writes the image of {@code device} to {@code out}. */
  static void write(byte[] device, byte[] segmentId, OutputStream out) throws IOException {
    if (device.length % SECTOR != 0) {
      throw new IllegalArgumentException("device size is not a whole number of sectors");
    }
    long sectors = device.length / SECTOR;
    CRC32 deviceCrc = new CRC32();
    deviceCrc.update(device);
    CRC32 forkCrc = new CRC32();
    int chunks = (device.length + CHUNK - 1) / CHUNK;
    ByteBuffer table = ByteBuffer.allocate(TABLE_HEADER + CHUNK_ENTRY * (chunks + 1));
    table.putInt(0x6D697368).putInt(1); // 'mish', version
    table.putLong(0).putLong(sectors).putLong(0); // first sector, sectors, data offset
    // buffersNeeded: the chunk's sectors plus 8, as hdiutil writes.
    table.putInt(CHUNK / SECTOR + 8).putInt(ENTIRE_DEVICE).put(new byte[24]);
    checksum(table, (int) deviceCrc.getValue());
    table.putInt(chunks + 1);

    long offset = 0;
    Deflater deflater = new Deflater(Deflater.BEST_COMPRESSION);
    byte[] buffer = new byte[CHUNK + CHUNK / 8];
    try {
      for (int start = 0; start < device.length; start += CHUNK) {
        int length = Math.min(CHUNK, device.length - start);
        deflater.reset();
        deflater.setInput(device, start, length);
        deflater.finish();
        int compressed = 0;
        while (!deflater.finished()) {
          if (compressed == buffer.length) {
            buffer = Arrays.copyOf(buffer, buffer.length * 2);
          }
          compressed += deflater.deflate(buffer, compressed, buffer.length - compressed);
        }
        int type = ZLIB;
        if (compressed < length) {
          out.write(buffer, 0, compressed);
          forkCrc.update(buffer, 0, compressed);
        } else {
          type = RAW;
          compressed = length;
          out.write(device, start, length);
          forkCrc.update(device, start, length);
        }
        table.putInt(type).putInt(0).putLong(start / SECTOR).putLong(length / SECTOR);
        table.putLong(offset).putLong(compressed);
        offset += compressed;
      }
    } finally {
      deflater.end();
    }
    table.putInt(TERMINATOR).putInt(0).putLong(sectors).putLong(0).putLong(offset).putLong(0);

    byte[] plist = plist(table.array()).getBytes(StandardCharsets.UTF_8);
    out.write(plist);

    CRC32 master = new CRC32();
    master.update(ByteBuffer.allocate(4).putInt((int) deviceCrc.getValue()).array());
    ByteBuffer koly = ByteBuffer.allocate(512);
    koly.putInt(0x6B6F6C79).putInt(4).putInt(512).putInt(1); // 'koly', version, size, flattened
    koly.putLong(0).putLong(0).putLong(offset); // running data fork offset, data fork
    koly.putLong(0).putLong(0); // resource fork
    koly.putInt(1).putInt(1).put(segmentId); // segment number and count, segment ID
    checksum(koly, (int) forkCrc.getValue());
    koly.putLong(offset).putLong(plist.length);
    koly.put(new byte[120]);
    checksum(koly, (int) master.getValue());
    koly.putInt(PARTITION_IMAGE).putLong(sectors);
    out.write(koly.array());
  }

  /** A UDIF checksum: CRC-32 type, 32 bits, and the value in the first of 32 words. */
  private static void checksum(ByteBuffer buffer, int crc) {
    buffer.putInt(CRC32_TYPE).putInt(32).putInt(crc).put(new byte[124]);
  }

  private static String plist(byte[] table) {
    String data = Base64.getMimeEncoder(68, new byte[] {'\n'}).encodeToString(table);
    String name = "whole disk (Apple_HFS : 0)";
    return """
    <?xml version="1.0" encoding="UTF-8"?>
    <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" \
    "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
    <plist version="1.0">
    <dict>
    <key>resource-fork</key>
    <dict>
    <key>blkx</key>
    <array>
    <dict>
    <key>Attributes</key>
    <string>0x0050</string>
    <key>CFName</key>
    <string>%s</string>
    <key>Data</key>
    <data>
    %s
    </data>
    <key>ID</key>
    <string>0</string>
    <key>Name</key>
    <string>%s</string>
    </dict>
    </array>
    </dict>
    </dict>
    </plist>
    """
        .formatted(name, data, name);
  }
}
