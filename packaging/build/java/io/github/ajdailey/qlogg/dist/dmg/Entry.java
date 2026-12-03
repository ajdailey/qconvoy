package io.github.ajdailey.qlogg.dist.dmg;

import java.nio.charset.StandardCharsets;
import java.util.List;

/**
 * A file ({@code data} its contents), a symbolic link ({@code data} its target) or a folder ({@code
 * children} not null) of a disk image volume. {@code finderFlags} is the Finder flags word of the
 * catalog record's Finder information.
 */
record Entry(
    String name,
    byte[] data,
    boolean executable,
    boolean link,
    List<Entry> children,
    int finderFlags) {

  /** Finder flag: the folder has a custom icon (on the root folder, {@code .VolumeIcon.icns}). */
  static final int HAS_CUSTOM_ICON = 0x0400;

  /** Finder flag: Finder does not show the item. */
  static final int IS_INVISIBLE = 0x4000;

  static Entry file(String name, byte[] data, boolean executable) {
    return new Entry(name, data, executable, false, null, 0);
  }

  static Entry folder(String name, List<Entry> children) {
    return new Entry(name, null, true, false, children, 0);
  }

  static Entry link(String name, String target) {
    return new Entry(name, target.getBytes(StandardCharsets.UTF_8), true, true, null, 0);
  }

  Entry withFinderFlags(int flags) {
    return new Entry(name, data, executable, link, children, flags);
  }

  boolean isFolder() {
    return children != null;
  }
}
