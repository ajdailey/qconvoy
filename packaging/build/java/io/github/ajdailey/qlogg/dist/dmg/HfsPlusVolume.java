package io.github.ajdailey.qlogg.dist.dmg;

import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Comparator;
import java.util.List;

/**
 * Writes an HFS+ volume image (Apple Technical Note TN1150): 4 KiB allocation blocks, no journal,
 * an empty extents overflow tree, no attributes file, and every fork in one extent. Layout in
 * blocks: the volume header in block 0, the allocation bitmap, the extents tree, the catalog tree,
 * the file contents in catalog order, and a last block holding the alternate volume header.
 */
final class HfsPlusVolume {
  static final int BLOCK = 4096;
  static final long MAC_EPOCH_OFFSET = 2082844800L;
  static final int ROOT_PARENT_ID = 1;
  static final int ROOT_FOLDER_ID = 2;
  static final int FIRST_USER_ID = 16;
  static final int UNKNOWN_USER = 99;
  static final int FOLDER_RECORD = 1;
  static final int FILE_RECORD = 2;
  static final int FOLDER_THREAD = 3;
  static final int FILE_THREAD = 4;
  static final int VOLUME_HEADER = 1024;
  static final int UUID_OFFSET = 80 + 24;
  private static final int MODE_FOLDER = 0040755;
  private static final int MODE_EXECUTABLE = 0100755;
  private static final int MODE_FILE = 0100644;
  private static final int MODE_LINK = 0120755;

  private HfsPlusVolume() {}

  /** One file, link or folder with its catalog node ID and, for a file or link, its extent. */
  private static final class Item {
    final Entry entry;
    final int id;
    final int parentId;
    int startBlock;
    int blocks;

    Item(Entry entry, int id, int parentId) {
      this.entry = entry;
      this.id = id;
      this.parentId = parentId;
    }
  }

  /** A catalog leaf record and the key it sorts by. */
  private record Record(int parentId, String name, byte[] bytes) {}

  /** The volume image of {@code root} and everything under it, with a zero volume UUID. */
  static byte[] write(Entry root, long unixSeconds) {
    int date = (int) (unixSeconds + MAC_EPOCH_OFFSET);
    List<Item> items = new ArrayList<>();
    items.add(new Item(root, ROOT_FOLDER_ID, ROOT_PARENT_ID));
    collect(root, ROOT_FOLDER_ID, items, new int[] {FIRST_USER_ID});

    // Record sizes do not depend on the extents, so the node count is known before the layout.
    int catalogNodes = 1 + BTree.countNodes(records(items, date));
    int fileBlocks = 0;
    for (Item item : items) {
      if (!item.entry.isFolder()) {
        item.blocks = (item.entry.data().length + BLOCK - 1) / BLOCK;
        fileBlocks += item.blocks;
      }
    }
    int bitmapBlocks = 1;
    int total;
    while (true) {
      total = 1 + bitmapBlocks + 1 + catalogNodes + fileBlocks + 1;
      int needed = (total + BLOCK * 8 - 1) / (BLOCK * 8);
      if (needed == bitmapBlocks) {
        break;
      }
      bitmapBlocks = needed;
    }
    int extentsStart = 1 + bitmapBlocks;
    int catalogStart = extentsStart + 1;
    int next = catalogStart + catalogNodes;
    for (Item item : items) {
      if (!item.entry.isFolder()) {
        item.startBlock = item.blocks == 0 ? 0 : next;
        next += item.blocks;
      }
    }

    byte[] image = new byte[Math.multiplyExact(total, BLOCK)];
    for (Item item : items) {
      if (!item.entry.isFolder()) {
        byte[] data = item.entry.data();
        System.arraycopy(data, 0, image, item.startBlock * BLOCK, data.length);
      }
    }
    for (int block = 0; block < next; block++) {
      image[BLOCK + block / 8] |= (byte) (0x80 >>> (block % 8));
    }
    int last = total - 1;
    image[BLOCK + last / 8] |= (byte) (0x80 >>> (last % 8));

    BTree.writeEmpty(image, extentsStart * BLOCK);
    BTree.write(image, catalogStart * BLOCK, catalogNodes, records(items, date));

    int files = 0;
    int folders = 0;
    for (Item item : items) {
      if (!item.entry.isFolder()) {
        files++;
      } else if (item.id != ROOT_FOLDER_ID) {
        folders++;
      }
    }
    ByteBuffer header = ByteBuffer.allocate(512);
    header.putShort((short) 0x482B); // 'H+'
    header.putShort((short) 4);
    header.putInt(0x100); // kHFSVolumeUnmountedBit
    header.putInt(0x31302E30); // '10.0'
    header.putInt(0); // journalInfoBlock
    header.putInt(date).putInt(date).putInt(0).putInt(date); // create, modify, backup, checked
    header.putInt(files).putInt(folders);
    header.putInt(BLOCK).putInt(total).putInt(total - next - 1);
    header.putInt(next); // nextAllocation
    header.putInt(BLOCK * 16).putInt(BLOCK * 16); // resource and data clump sizes
    header.putInt(FIRST_USER_ID + items.size() - 1); // nextCatalogID
    header.putInt(1); // writeCount
    header.putLong(1); // encodingsBitmap: MacRoman
    header.put(new byte[32]); // finderInfo; setUuid writes words 6 and 7
    fork(header, (long) bitmapBlocks * BLOCK, bitmapBlocks * BLOCK, 1, bitmapBlocks);
    fork(header, BTree.NODE, BTree.NODE, extentsStart, 1);
    fork(header, (long) catalogNodes * BTree.NODE, BTree.NODE, catalogStart, catalogNodes);
    fork(header, 0, 0, 0, 0); // attributes file
    fork(header, 0, 0, 0, 0); // startup file
    System.arraycopy(header.array(), 0, image, VOLUME_HEADER, 512);
    System.arraycopy(header.array(), 0, image, image.length - VOLUME_HEADER, 512);
    return image;
  }

  /** Writes the 64-bit volume UUID into finderInfo words 6 and 7 of both volume headers. */
  static void setUuid(byte[] image, byte[] uuid) {
    System.arraycopy(uuid, 0, image, VOLUME_HEADER + UUID_OFFSET, 8);
    System.arraycopy(uuid, 0, image, image.length - VOLUME_HEADER + UUID_OFFSET, 8);
  }

  /** Adds the children of {@code folder} to {@code items}, in catalog order, depth first. */
  private static void collect(Entry folder, int folderId, List<Item> items, int[] nextId) {
    List<Entry> children = new ArrayList<>(folder.children());
    Collections.sort(
        children,
        new Comparator<Entry>() {
          @Override
          public int compare(Entry a, Entry b) {
            return compareNames(a.name(), b.name());
          }
        });
    for (int i = 0; i < children.size(); i++) {
      Entry child = children.get(i);
      checkName(child.name());
      if (i > 0 && compareNames(children.get(i - 1).name(), child.name()) == 0) {
        throw new IllegalArgumentException("names differ only in case: " + child.name());
      }
      Item item = new Item(child, nextId[0]++, folderId);
      items.add(item);
      if (child.isFolder()) {
        collect(child, item.id, items, nextId);
      }
    }
  }

  private static void checkName(String name) {
    if (name.isEmpty() || name.length() > 255) {
      throw new IllegalArgumentException("name length must be 1 to 255: " + name);
    }
    for (int i = 0; i < name.length(); i++) {
      char c = name.charAt(i);
      if (c < 0x20 || c > 0x7E || c == ':' || c == '/') {
        throw new IllegalArgumentException("name is not printable ASCII without ':': " + name);
      }
    }
  }

  /** HFS+ case-insensitive name order, which for ASCII folds A-Z to a-z. */
  static int compareNames(String a, String b) {
    int length = Math.min(a.length(), b.length());
    for (int i = 0; i < length; i++) {
      int difference = fold(a.charAt(i)) - fold(b.charAt(i));
      if (difference != 0) {
        return difference;
      }
    }
    return a.length() - b.length();
  }

  private static char fold(char c) {
    return c >= 'A' && c <= 'Z' ? (char) (c + ('a' - 'A')) : c;
  }

  /** The catalog leaf records in key order: a record and a thread record per item. */
  private static List<byte[]> records(List<Item> items, int date) {
    int[] valence = new int[FIRST_USER_ID + items.size()];
    for (Item item : items) {
      if (item.id != ROOT_FOLDER_ID) {
        valence[item.parentId]++;
      }
    }
    List<Record> records = new ArrayList<>();
    for (Item item : items) {
      Entry entry = item.entry;
      ByteBuffer data;
      int threadType;
      if (entry.isFolder()) {
        data = ByteBuffer.allocate(88);
        data.putShort((short) FOLDER_RECORD).putShort((short) 0); // flags
        data.putInt(valence[item.id]).putInt(item.id);
        dates(data, date);
        permissions(data, MODE_FOLDER);
        data.put(new byte[8]).putShort((short) entry.finderFlags()).put(new byte[6]); // userInfo
        data.put(new byte[16]); // finderInfo
        data.putInt(0).putInt(0); // textEncoding, folderCount
        threadType = FOLDER_THREAD;
      } else {
        data = ByteBuffer.allocate(248);
        data.putShort((short) FILE_RECORD).putShort((short) 0x2); // kHFSThreadExistsMask
        data.putInt(0).putInt(item.id);
        dates(data, date);
        permissions(
            data, entry.link() ? MODE_LINK : entry.executable() ? MODE_EXECUTABLE : MODE_FILE);
        if (entry.link()) {
          data.putInt(0x736C6E6B).putInt(0x72686170); // 'slnk', 'rhap'
        } else {
          data.put(new byte[8]);
        }
        data.putShort((short) entry.finderFlags()).put(new byte[6]); // rest of userInfo
        data.put(new byte[16]); // finderInfo
        data.putInt(0).putInt(0); // textEncoding, reserved2
        fork(data, entry.data().length, 0, item.startBlock, item.blocks);
        fork(data, 0, 0, 0, 0); // resource fork
        threadType = FILE_THREAD;
      }
      byte[] record = concat(key(item.parentId, entry.name()), data.array());
      records.add(new Record(item.parentId, entry.name(), record));
      ByteBuffer thread = ByteBuffer.allocate(10 + 2 * entry.name().length());
      thread.putShort((short) threadType).putShort((short) 0).putInt(item.parentId);
      name(thread, entry.name());
      records.add(new Record(item.id, "", concat(key(item.id, ""), thread.array())));
    }
    Collections.sort(
        records,
        new Comparator<Record>() {
          @Override
          public int compare(Record a, Record b) {
            int parent = Integer.compareUnsigned(a.parentId(), b.parentId());
            return parent != 0 ? parent : compareNames(a.name(), b.name());
          }
        });
    List<byte[]> bytes = new ArrayList<>();
    for (Record record : records) {
      bytes.add(record.bytes());
    }
    return bytes;
  }

  private static void dates(ByteBuffer data, int date) {
    data.putInt(date).putInt(date).putInt(date).putInt(date).putInt(0);
  }

  private static void permissions(ByteBuffer data, int mode) {
    data.putInt(UNKNOWN_USER).putInt(UNKNOWN_USER);
    data.put((byte) 0).put((byte) 0).putShort((short) mode).putInt(0);
  }

  /** An HFSPlusCatalogKey: key length, parent ID and the name as UTF-16. */
  private static byte[] key(int parentId, String name) {
    ByteBuffer key = ByteBuffer.allocate(8 + 2 * name.length());
    key.putShort((short) (6 + 2 * name.length())).putInt(parentId);
    name(key, name);
    return key.array();
  }

  private static void name(ByteBuffer buffer, String name) {
    buffer.putShort((short) name.length());
    for (int i = 0; i < name.length(); i++) {
      buffer.putChar(name.charAt(i));
    }
  }

  /** An HFSPlusForkData with one extent. */
  private static void fork(ByteBuffer buffer, long size, int clump, int start, int blocks) {
    buffer.putLong(size).putInt(clump).putInt(blocks);
    buffer.putInt(blocks == 0 ? 0 : start).putInt(blocks);
    buffer.put(new byte[56]);
  }

  private static byte[] concat(byte[] a, byte[] b) {
    byte[] result = Arrays.copyOf(a, a.length + b.length);
    System.arraycopy(b, 0, result, a.length, b.length);
    return result;
  }
}
