// Single background job per editor. No editor or processor references on the worker.
struct ImportJob {
    StringArray paths;
    File root, installed;
    String error;
    std::atomic<bool> done{false}, cancelled{false};
    std::atomic<int> percent{0};
    int generation = 0, target = -1;
    uint8 mode = 0;
    // Only process our freshly staged records. Never use a pre-existing
    // library's manifest to decide which originals may be moved.
    std::vector<std::pair<File, File>> originals;
    bool planMove(const File &scratch, const File &parent) {
        StringArray lines;
        scratch.getChildFile("sources.tsv").readLines(lines);
        lines.removeEmptyStrings();
        if (lines.isEmpty()) return false;
        std::set<String> inUse;
        for (auto &dir : parent.findChildFiles(File::findDirectories, false, "@=L-*")) {
            StringArray linked;
            dir.getChildFile("sources.tsv").readLines(linked);
            for (auto &line : linked) inUse.insert(line.upToFirstOccurrenceOf("\t", false, false).toLowerCase());
        }
        for (auto &line : lines) {
            auto row = StringArray::fromTokens(line, "\t", "");
            if (row.size() != 2 || !File::isAbsolutePath(row[0]) || !row[1].startsWith("Originals/")) return false;
            File src(row[0]);
            auto dst = installed.getChildFile(row[1]);
            bool requested = false;
            for (const auto &path : paths)
                if (src == File(path) || (File(path).isDirectory() && src.isAChildOf(File(path)))) requested = true;
            if (!requested || !dst.isAChildOf(installed.getChildFile("Originals")) || src.isAChildOf(root) || src.isSymbolicLink() ||
                src.getFileName() != dst.getFileName() || inUse.contains(row[0].toLowerCase())) return false;
            originals.emplace_back(src, dst);
        }
        return true;
    }
    std::thread worker;
    ~ImportJob() {
        cancelled = true;
        if (worker.joinable())
            worker.join();
    }
    static bool progress(void *ptr, int value) {
        auto &job = *static_cast<ImportJob *>(ptr);
        if (value >= 0)
            job.percent = value;
        return !job.cancelled;
    }
    void run() {
        if (paths.isEmpty()) {
            InterProcessLock lock("EmberStageImport");
            InterProcessLock::ScopedLockType guard(lock);
            if (guard.isLocked()) updateIndex();
            else error = "Library is busy.";
            return;
        }
        auto parent = root.getChildFile("Artist Programs");
        auto scratch = root.getChildFile(".ember-" + Uuid().toString());
        if (parent.createDirectory().failed() || scratch.createDirectory().failed()) {
            error = "Cannot write to the library. Choose a writable library folder.";
            return;
        }
        struct Clean {
            File dir;
            ~Clean() { if (dir.exists()) dir.deleteRecursively(); }
        } cleanup{scratch};
        char result[2048]{};
        if (!em_import(mode, paths.joinIntoString("\n").toRawUTF8(), scratch.getFullPathName().toRawUTF8(),
                       progress, this, result, sizeof(result))) {
            error = String::fromUTF8(result);
            return;
        }
        InterProcessLock lock("EmberStageImport");
        if (!lock.enter(5000)) {
            error = "Library is busy. Try again.";
            return;
        }
        struct Unlock { InterProcessLock &l; ~Unlock() { l.exit(); } } unlock{lock};
        if (cancelled) return;
        auto name = String::fromUTF8(result);
        installed = parent.getChildFile(name);
        if (!name.startsWithChar('@') || installed.getParentDirectory() != parent) {
            error = "Invalid library entry";
            return;
        }
        if (mode == 2 && (installed.exists() || !planMove(scratch, parent))) {
            error = "Already managed or linked. Original files kept.";
            return;
        }
        if (cancelled) return;
        percent = 99;
        if (installed.exists()) {
            if (!installed.getChildFile("import.tsv").hasIdenticalContentTo(scratch.getChildFile("import.tsv"))) {
                error = "This name is already in use in the library.";
                return;
            }
        } else if (!scratch.moveFileTo(installed)) {
            error = "Cannot add the new collection.";
            return;
        }
        if (installed.getChildFile("Stage 4 OS.zip").existsAsFile() &&
            !root.getChildFile("Ember OS.txt").replaceWithText(name)) {
            error = "Cannot save the local OS reference.";
            return;
        }
        updateIndex();
        if (mode == 2 && error.isEmpty()) {
            // Keep the original in place on any failure. Archives are preserved
            // byte for byte, including unrecognized members.
            for (auto &[src, dst] : originals)
                if (cancelled || !dst.existsAsFile() || !src.hasIdenticalContentTo(dst)) {
                    error = "Source changed. Library copy saved, originals kept.";
                    return;
                }
            for (auto &[src, dst] : originals)
                if (cancelled || src.isSymbolicLink() || !src.hasIdenticalContentTo(dst) || !src.moveToTrash()) {
                    error = "Files added. Some originals could not be moved.";
                    return;
                }
        }
    }
    void updateIndex() {
        percent = 99;
        char result[2048]{};
        TemporaryFile index(root.getChildFile("Ember Sounds.tsv"));
        if (!em_import(0, "", index.getFile().getFullPathName().toRawUTF8(), progress, this, result, sizeof(result)) ||
            !index.overwriteTargetFileWithTemporary()) {
            error = "Imported, but could not update the sound index. Try importing again.";
            return;
        }
        percent = 100;
    }
};
std::unique_ptr<ImportJob> importing;
static String importPatterns() {
    char patterns[4096]{};
    em_import_patterns(patterns, sizeof(patterns));
    return String::fromUTF8(patterns);
}
static bool acceptsImport(const File &f) {
    return f.hasFileExtension("emberpreset") ||
           em_import_ext(f.getFileExtension().substring(1).toRawUTF8());
}
void rescanImports() {
    if (p.libraryPaths().root == File{} || importing) return;
    startImport({}, -1, true);
}
void startImport(const StringArray &paths, int target = -1, bool rescan = false, int mode = -1, int generation = -1) {
    if (paths.isEmpty() && !rescan) return;
    if (importing)
        return flash("IMPORT", "Finish the current import first");
    for (const auto &s : paths)
        if (File(s).hasFileExtension("emberpreset")) {
            if (paths.size() != 1)
                return presetResult(Result::fail("Open an Ember preset separately from Nord files."));
            libraryView.close();
            return presetFile(File(s), false);
        }
    if (!rescan && mode < 0)
        return libraryView.askStorage(paths, target);
    if (!rescan) libraryView.close();
    auto job = std::make_unique<ImportJob>();
    job->root = p.libraryPaths().root;
    if (job->root == File{})
        job->root = SoundLibrary::preferences().getSiblingFile("Library");
    job->paths = paths;
    job->target = target;
    job->generation = generation < 0 ? p.generation.load() : generation;
    job->mode = (uint8)jmax(0, mode);
    job->worker = std::thread([j = job.get()] {
        try { j->run(); }
        catch (...) { j->error = "Import failed. Check disk space and file contents."; }
        j->done = true;
    });
    importing = std::move(job);
    if (!rescan) libraryView.open(Library::manager);
}
void finishImport() {
    if (!importing) return;
    if (!importing->done) {
        if (libraryView.isVisible()) libraryView.repaint();
        return;
    }
    auto job = std::move(importing);
    if (job->cancelled) return libraryView.repaint();
    if (job->error.isNotEmpty()) {
        libraryView.importNote = job->error;
        libraryView.repaint();
        if (!libraryView.isVisible() || libraryView.page != Library::manager)
            presetResult(Result::fail(job->error));
        return;
    }
    if (p.libraryPaths().root == File{}) {
        auto result = p.bindImportRoot(job->root);
        if (result.failed()) return presetResult(result);
    }
    localPianos.clear();
    synBanks.clear();
    if (p.libraryPaths().root != job->root || !libraryView.isVisible() || libraryView.page != Library::manager)
        return;
    if (job->paths.isEmpty()) {
        auto query = libraryView.search.getText();
        libraryView.populate(Library::manager);
        libraryView.search.setText(query, false);
        libraryView.filter();
        return;
    }
    libraryView.showImport(job->installed, p.generation.load() == job->generation && !p.busy(), job->target);
}
