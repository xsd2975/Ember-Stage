// Runtime paths belong to the instrument, never to the DAW's working directory.
struct SoundLibrary {
    File root, sample, mirror;
    static constexpr auto white = "Piano Library/Grand Piano/P0005 - White Grand M 6.3.npno";

    static File module() {
        return File::getSpecialLocation(File::currentExecutableFile).getParentDirectory();
    }
    static File preferences() {
        auto custom = SystemStats::getEnvironmentVariable("EMBER_LIBRARY_CONFIG", {});
        if (File::isAbsolutePath(custom))
            return File(custom);
        return File::getSpecialLocation(File::userApplicationDataDirectory)
            .getChildFile("Ember Stage/Ember Stage.library");
    }
    static bool valid(const File &dir) {
        if (dir != File{})
            for (auto child : {"Piano Library", "Sample Library 4", "Artist Programs"})
                if (dir.getChildFile(child).isDirectory())
                    return true;
        return false;
    }
    static SoundLibrary at(const File &dir, String synth = {}, String index = {}) {
        if (!valid(dir))
            return {};
        SoundLibrary lib{dir};
        if (synth.isEmpty())
            synth = "Sample Library 4/Strings/S0596 - SymphStr Leg Soft Amb 4.1.nsmp4";
        auto file = dir.getChildFile(synth);
        if (file.isAChildOf(dir) && file.hasFileExtension("nsmp4") && file.existsAsFile())
            lib.sample = file;
        if (index.isNotEmpty()) {
            auto path = dir.getChildFile(index);
            if (path.existsAsFile())
                lib.mirror = path;
        }
        return lib;
    }
    static SoundLibrary read(const File &config) {
        if (!config.existsAsFile() || config.getSize() > 8192)
            return {};
        auto lines = StringArray::fromLines(config.loadFileAsString());
        lines.trim();
        if (lines[0].isEmpty())
            return {};
        return at(config.getParentDirectory().getChildFile(lines[0]), lines[1], lines[2]);
    }
    static SoundLibrary discover() {
        auto dir = module();
        auto local = read(dir.getChildFile("Ember Stage.library"));
        // A self-contained test/portable installation explicitly points at itself.
        if (local.root == dir)
            return local;
        auto shared = read(preferences());
        if (shared.root != File{})
            return shared;
        if (local.root != File{})
            return local;
        return at(dir.getChildFile("Library"));
    }
    Result persist() const {
        auto config = preferences();
        if (!valid(root))
            return Result::fail("Choose the parent folder containing Piano Library, Sample Library 4 or Artist Programs.");
        auto made = config.getParentDirectory().createDirectory();
        if (made.failed())
            return made;
        String text = root.getFullPathName() + "\n";
        if (sample != File{} || mirror != File{}) {
            if (sample != File{})
                text << sample.getRelativePathFrom(root);
            text << "\n" << mirror.getFullPathName() << "\n";
        }
        if (!config.replaceWithText(text, false, false, "\n"))
            return Result::fail("Cannot save " + config.getFullPathName());
        return Result::ok();
    }

    // Only managed files move with the library. A file opened elsewhere
    // keeps its original identity even if the library has the same basename.
    String store(const String &path) const {
        if (root != File{} && File::isAbsolutePath(path) && File(path).isAChildOf(root))
            return "@library/" + File(path).getRelativePathFrom(root).replaceCharacter('\\', '/');
        return path;
    }
    String resolve(const String &path) const {
        if (root == File{} || path.isEmpty())
            return path;
        String relative;
        if (path.startsWith("@library/")) {
            relative = path.substring(9);
        } else {
            if (!File::isAbsolutePath(path) || File(path).existsAsFile())
                return path;
            // Old host states saved only an absolute path. Recover an exact
            // managed subtree when its drive or parent directory has moved.
            auto normal = path.replaceCharacter('\\', '/');
            int start = jmax(normal.lastIndexOfIgnoreCase("/Piano Library/"),
                             normal.lastIndexOfIgnoreCase("/Sample Library 4/"));
            if (start < 0)
                return path;
            relative = normal.substring(start + 1);
        }
        if (relative.isEmpty() || File::isAbsolutePath(relative) || relative.containsChar(':') ||
            StringArray::fromTokens(relative, "/\\", "").contains(".."))
            return path;
        auto file = root.getChildFile(relative);
        return file.isAChildOf(root) ? file.getFullPathName() : path;
    }
};
