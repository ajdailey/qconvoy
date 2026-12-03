package io.github.ajdailey.qlogg.dist.dmg;

import java.io.IOException;
import java.io.OutputStream;
import java.nio.file.DirectoryStream;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.attribute.PosixFilePermission;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.time.Instant;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/**
 * Writes a compressed (UDZO) macOS disk image holding one HFS+ volume, with no partition map.
 *
 * <p>Usage: {@code DmgImage [--link <name>=<target>]... [--volume-icon <icns>] <volume name>
 * <ISO-8601 instant> <dir> <out.dmg>}. The volume holds every entry under {@code dir}, a symbolic
 * link {@code name} to {@code target} for each {@code --link}, and with {@code --volume-icon} that
 * file as an invisible {@code .VolumeIcon.icns} with the root folder's custom-icon flag set. The
 * output depends only on the arguments and the tree's names, contents, symbolic link targets and
 * owner-execute bits: entries are sorted by name, every date is the instant, every owner is 99 (the
 * HFS+ unknown user, which macOS shows as the user viewing the volume), modes are 755 or 644 from
 * the owner-execute bit, and the volume UUID and UDIF segment ID are digests of the volume. Names
 * must be printable ASCII without {@code :}. The tree must be on a POSIX file system.
 */
public final class DmgImage {
  static final String VOLUME_ICON = ".VolumeIcon.icns";

  private DmgImage() {}

  public static void main(String[] args) throws IOException {
    List<Entry> extra = new ArrayList<>();
    byte[] icon = null;
    int i = 0;
    while (i + 1 < args.length && args[i].startsWith("--")) {
      String value = args[i + 1];
      if (args[i].equals("--link")) {
        int equals = value.indexOf('=');
        if (equals <= 0) {
          throw new IllegalArgumentException("--link takes <name>=<target>: " + value);
        }
        extra.add(Entry.link(value.substring(0, equals), value.substring(equals + 1)));
      } else if (args[i].equals("--volume-icon")) {
        icon = Files.readAllBytes(Path.of(value));
      } else {
        throw new IllegalArgumentException("unknown option " + args[i]);
      }
      i += 2;
    }
    if (args.length - i != 4) {
      throw new IllegalArgumentException(
          "usage: DmgImage [--link <name>=<target>]... [--volume-icon <icns>] <volume name>"
              + " <instant> <dir> <out.dmg>");
    }
    List<Entry> children = read(Path.of(args[i + 2]).toAbsolutePath());
    children.addAll(extra);
    Entry root = root(args[i], children, icon);
    try (OutputStream out = Files.newOutputStream(Path.of(args[i + 3]))) {
      write(root, Instant.parse(args[i + 1]).getEpochSecond(), out);
    }
  }

  /**
   * The volume's root folder named {@code volumeName}; with {@code icon} not null, it adds {@code
   * .VolumeIcon.icns} and sets the custom-icon flag.
   */
  static Entry root(String volumeName, List<Entry> children, byte[] icon) {
    if (icon == null) {
      return Entry.folder(volumeName, children);
    }
    List<Entry> withIcon = new ArrayList<>(children);
    withIcon.add(Entry.file(VOLUME_ICON, icon, false).withFinderFlags(Entry.IS_INVISIBLE));
    return Entry.folder(volumeName, withIcon).withFinderFlags(Entry.HAS_CUSTOM_ICON);
  }

  /** Writes the disk image of the volume whose root folder is {@code root}. */
  static void write(Entry root, long unixSeconds, OutputStream out) throws IOException {
    byte[] volume = HfsPlusVolume.write(root, unixSeconds);
    byte[] digest = sha256(volume);
    HfsPlusVolume.setUuid(volume, Arrays.copyOfRange(digest, 0, 8));
    Udif.write(volume, Arrays.copyOfRange(digest, 8, 24), out);
  }

  /** The entries under {@code dir}, in the order the directory lists them. */
  static List<Entry> read(Path dir) throws IOException {
    List<Entry> entries = new ArrayList<>();
    try (DirectoryStream<Path> stream = Files.newDirectoryStream(dir)) {
      for (Path path : stream) {
        String name = path.getFileName().toString();
        if (Files.isSymbolicLink(path)) {
          entries.add(Entry.link(name, Files.readSymbolicLink(path).toString()));
        } else if (Files.isDirectory(path, LinkOption.NOFOLLOW_LINKS)) {
          entries.add(Entry.folder(name, read(path)));
        } else {
          boolean executable =
              Files.getPosixFilePermissions(path, LinkOption.NOFOLLOW_LINKS)
                  .contains(PosixFilePermission.OWNER_EXECUTE);
          entries.add(Entry.file(name, Files.readAllBytes(path), executable));
        }
      }
    }
    return entries;
  }

  private static byte[] sha256(byte[] data) {
    try {
      return MessageDigest.getInstance("SHA-256").digest(data);
    } catch (NoSuchAlgorithmException e) {
      throw new IllegalStateException(e);
    }
  }
}
