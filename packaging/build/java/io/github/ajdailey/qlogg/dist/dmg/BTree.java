package io.github.ajdailey.qlogg.dist.dmg;

import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;

/**
 * Writes HFS+ B-trees of 4 KiB nodes: the catalog tree from its leaf records in key order, and the
 * empty extents overflow tree. Node 0 is the header node, the leaf nodes follow from node 1, then
 * each index level above them; the root is the last node and every node is in use. Each node is
 * filled in order until the next record does not fit; an index record holds the first key of its
 * child and the child's node number.
 */
final class BTree {
  static final int NODE = 4096;
  static final int DESCRIPTOR = 14;
  static final byte LEAF = -1;
  static final byte INDEX = 0;
  static final byte HEADER = 1;
  static final int CATALOG_MAX_KEY = 516;
  static final int EXTENTS_MAX_KEY = 10;

  /** kBTBigKeysMask. */
  static final int BIG_KEYS = 0x2;

  /** kBTVariableIndexKeysMask. */
  static final int VARIABLE_INDEX_KEYS = 0x4;

  private BTree() {}

  /** The leaf and index nodes, every level, that {@code records} need; the header excluded. */
  static int countNodes(List<byte[]> records) {
    List<byte[]> level = records;
    int nodes = 0;
    while (true) {
      List<List<byte[]>> packed = pack(level);
      nodes += packed.size();
      if (packed.size() == 1) {
        return nodes;
      }
      level = new ArrayList<>();
      for (List<byte[]> node : packed) {
        level.add(indexRecord(node.get(0), 0));
      }
    }
  }

  /** Writes the catalog tree of {@code nodes} nodes, header included, at {@code offset}. */
  static void write(byte[] image, int offset, int nodes, List<byte[]> records) {
    List<byte[]> level = records;
    int nextNode = 1;
    int height = 1;
    int lastLeaf = 0;
    int root;
    while (true) {
      List<List<byte[]>> packed = pack(level);
      int first = nextNode;
      List<byte[]> parents = new ArrayList<>();
      for (int i = 0; i < packed.size(); i++) {
        int number = first + i;
        int fLink = i + 1 < packed.size() ? number + 1 : 0;
        int bLink = i > 0 ? number - 1 : 0;
        byte kind = height == 1 ? LEAF : INDEX;
        byte[] node = node(fLink, bLink, kind, height, packed.get(i));
        System.arraycopy(node, 0, image, offset + number * NODE, NODE);
        parents.add(indexRecord(packed.get(i).get(0), number));
      }
      nextNode += packed.size();
      if (height == 1) {
        lastLeaf = nextNode - 1;
      }
      if (packed.size() == 1) {
        root = first;
        break;
      }
      level = parents;
      height++;
    }
    if (nextNode != nodes) {
      throw new IllegalStateException("catalog has " + nextNode + " nodes, expected " + nodes);
    }
    byte[] header = new byte[NODE];
    headerNode(
        header,
        height,
        root,
        records.size(),
        1,
        lastLeaf,
        CATALOG_MAX_KEY,
        nodes,
        BIG_KEYS | VARIABLE_INDEX_KEYS);
    System.arraycopy(header, 0, image, offset, NODE);
  }

  /** Writes an empty extents overflow tree, its header node only, at {@code offset}. */
  static void writeEmpty(byte[] image, int offset) {
    byte[] header = new byte[NODE];
    headerNode(header, 0, 0, 0, 0, 0, EXTENTS_MAX_KEY, 1, BIG_KEYS);
    System.arraycopy(header, 0, image, offset, NODE);
  }

  /** Splits records into nodes in order, each filled until the next record does not fit. */
  private static List<List<byte[]>> pack(List<byte[]> records) {
    List<List<byte[]>> nodes = new ArrayList<>();
    List<byte[]> node = new ArrayList<>();
    int used = DESCRIPTOR + 2;
    for (byte[] record : records) {
      int cost = record.length + 2;
      if (used + cost > NODE) {
        nodes.add(node);
        node = new ArrayList<>();
        used = DESCRIPTOR + 2;
      }
      node.add(record);
      used += cost;
    }
    nodes.add(node);
    return nodes;
  }

  /** An index record pointing to {@code child}, keyed by the first record's key. */
  private static byte[] indexRecord(byte[] firstRecord, int child) {
    int keyLength = 2 + (((firstRecord[0] & 0xFF) << 8) | (firstRecord[1] & 0xFF));
    ByteBuffer record = ByteBuffer.allocate(keyLength + 4);
    record.put(firstRecord, 0, keyLength).putInt(child);
    return record.array();
  }

  /**
   * A node: the descriptor, the records from offset 14, then the record offsets from the end of the
   * node backward, ending with the offset of the free space.
   */
  private static byte[] node(int fLink, int bLink, byte kind, int height, List<byte[]> records) {
    byte[] node = new byte[NODE];
    ByteBuffer buffer = ByteBuffer.wrap(node);
    buffer.putInt(fLink).putInt(bLink).put(kind).put((byte) height);
    buffer.putShort((short) records.size()).putShort((short) 0);
    int offset = DESCRIPTOR;
    for (int i = 0; i < records.size(); i++) {
      byte[] record = records.get(i);
      System.arraycopy(record, 0, node, offset, record.length);
      buffer.putShort(NODE - 2 * (i + 1), (short) offset);
      offset += record.length;
    }
    buffer.putShort(NODE - 2 * (records.size() + 1), (short) offset);
    return node;
  }

  /**
   * Writes a header node of a tree of {@code totalNodes} nodes, all in use: the header record, a
   * zero user data record and the map record.
   */
  private static void headerNode(
      byte[] node,
      int depth,
      int root,
      int leafRecords,
      int firstLeaf,
      int lastLeaf,
      int maxKeyLength,
      int totalNodes,
      int attributes) {
    ByteBuffer buffer = ByteBuffer.wrap(node);
    buffer.putInt(0).putInt(0).put(HEADER).put((byte) 0).putShort((short) 3).putShort((short) 0);
    buffer.putShort((short) depth).putInt(root).putInt(leafRecords);
    buffer.putInt(firstLeaf).putInt(lastLeaf);
    buffer.putShort((short) NODE).putShort((short) maxKeyLength);
    buffer.putInt(totalNodes).putInt(0); // freeNodes
    buffer.putShort((short) 0).putInt(NODE); // reserved1, clumpSize
    buffer.put((byte) 0).put((byte) 0).putInt(attributes); // btreeType, keyCompareType
    int map = DESCRIPTOR + 106 + 128;
    if (totalNodes > (NODE - map - 8) * 8) {
      throw new IllegalStateException("B-tree of " + totalNodes + " nodes needs a map node");
    }
    for (int i = 0; i < totalNodes; i++) {
      node[map + i / 8] |= (byte) (0x80 >>> (i % 8));
    }
    buffer.putShort(NODE - 2, (short) DESCRIPTOR);
    buffer.putShort(NODE - 4, (short) (DESCRIPTOR + 106));
    buffer.putShort(NODE - 6, (short) map);
    buffer.putShort(NODE - 8, (short) (NODE - 8));
  }
}
