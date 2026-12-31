// Stage 4 section files are read-only. Append an audition row to the
// current browser, never replace a user slot on import.
static int factorySection(const File &file) {
    return file.hasFileExtension("ns4o")   ? 0
           : file.hasFileExtension("ns4n") ? 1
           : file.hasFileExtension("ns4y") ? 2
                                           : -1;
}
static bool isSectionFile(const File &file) { return factorySection(file) >= 0; }
File sectionSource(uint32 id, bool piano, File source = {}) {
    if (!id || p.library(0) == File{})
        return {};
    auto root = p.artistFolder().getParentDirectory();
    auto resolve = [&](const File &index, int nameCol, int pathCol, int lenCol, bool tsv) -> File {
        if (index.getSize() > 8 * 1024 * 1024)
            return {};
        StringArray lines;
        index.readLines(lines);
        for (auto &line : lines) {
            auto row = StringArray::fromTokens(line, tsv ? "\t" : ",", tsv ? "" : "\"");
            if (row.size() <= std::max({nameCol, pathCol, lenCol}))
                continue;
            auto name = row[nameCol].unquoted();
            if (!tsv)
                name = name.fromLastOccurrenceOf("/", false, false).upToLastOccurrenceOf(".", false, false);
            if (em_library_id(name.toRawUTF8()) != id &&
                !(piano && !tsv && em_library_id(name.replaceCharacter('_', ' ').toRawUTF8()) == id))
                continue;
            auto relative = row[pathCol].unquoted();
            if (File::isAbsolutePath(relative))
                continue;
            auto f = root.getChildFile(relative);
            if (f.isAChildOf(root) && f.hasFileExtension(piano ? "npno" : "nsmp4") && f.existsAsFile() &&
                librarySize(f) == row[lenCol].unquoted().getLargeIntValue())
                return f;
        }
        return {};
    };
    if (source != File{} && source.isAChildOf(p.artistFolder())) {
        auto local = resolve(source.getSiblingFile("instruments.tsv"), 0, 2, 1, true);
        if (local != File{}) return local;
    }
    auto global = resolve(root.getChildFile("Ember Sounds.tsv"), 0, 2, 1, true);
    if (global != File{}) return global;
    for (auto &manifest : p.artistFolder().findChildFiles(File::findFiles, true, "instruments.tsv")) {
        auto found = resolve(manifest, 0, 2, 1, true);
        if (found != File{})
            return found;
    }
    auto found = resolve(root.getChildFile("index.csv"), 8, 7, 9, false);
    return found != File{} ? found : resolve(root.getChildFile("collection-samples.csv"), 1, 3, 4, false);
}
String readSectionFile(const File &file, LayerPatch &patch) {
    int sec = factorySection(file);
    uint8 bytes[541]{};
    auto size = em_link_read(file.getFullPathName().toRawUTF8(), bytes, sizeof(bytes));
    if (sec < 0 || size < 165 || size > sizeof(bytes))
        return "Cannot read Stage 4 section file";
    uint32 ids[7]{};
    patch.mask =
        em_section(bytes, (size_t)size, (uint8)sec, patch.body.io.delta, ids);
    if (!patch.mask)
        return "Invalid, unsupported or empty section";
    patch.name = file.getFileNameWithoutExtension();
    patch.category = "Imported";
    for (int i = 0; i < 7; ++i) {
        if (!(patch.mask & (1 << i)))
            continue;
        if (sec == 1 || (sec == 2 && !patch.get(layerBits[i]) && !patch.get(layerBits[i] + 80))) {
            auto f = sectionSource(ids[i], sec == 1, file);
            if (f == File{})
                return String(sec == 1 ? "Missing piano " : "Missing sample ") +
                       String::toHexString((int)ids[i]).toUpperCase();
            patch.body.paths[i] = f.getFullPathName();
        }
    }
    return {};
}
void loadSectionFile(const File &file) {
    syncEditor();
    auto &lib = libraryView;
    bool parts = lib.isVisible() && lib.page == Library::parts;
    auto fail = [&](String error) {
        if (parts) {
            lib.cancelAudition();
            lib.notice = error;
            lib.repaint();
        } else
            flash("PRESET", error);
    };
    if (!p.programReady() || p.busy())
        return fail("Program not ready");
    int sec = factorySection(file);
    LayerPatch patch;
    auto error = readSectionFile(file, patch);
    if (error.isNotEmpty())
        return fail(error);
    int target = parts && !lib.storing && lib.section == sec ? lib.target : -1;
    if (target >= 0 && std::popcount((unsigned)patch.mask) != 1)
        return fail("Select Section for multiple layers");
    exitProgramUI();
    lib.openParts(sec, target, false);
    if (!lib.isVisible() || lib.page != Library::parts || lib.section != sec || lib.storing || p.busy())
        return;
    for (int i = 0; i < lib.count(1); ++i)
        if (lib.items[lib.hits[i]].file == file) {
            lib.choice = i;
            lib.reveal();
            return lib.choosePart(true);
        }
    if ((int)lib.slots.size() < Piano::partCapacity(sec))
        lib.slots.resize(Piano::partCapacity(sec));
    String code = file.getFileExtension().substring(1).toUpperCase() + "  ";
    for (int j = 0; j < 3; ++j) {
        int i = sectionParts[sec][j];
        if (i >= 0 && (patch.mask & (1 << i)))
            code += String::charToString('A' + j);
    }
    lib.groups.addIfNotAlreadyThere(patch.category);
    lib.items.push_back({patch.name, patch.category, code,
                         (patch.name + " " + patch.category + " " + code).toLowerCase(), file,
                         (int)lib.slots.size(), false});
    lib.slots.push_back(std::move(patch));
    lib.filter();
    lib.choice = (int)lib.hits.size() - 1;
    lib.reveal();
    lib.choosePart(true);
}
void browseSectionFile() {
    browser = std::make_unique<FileChooser>("Open Stage 4 section",
                                            File::getSpecialLocation(File::userDocumentsDirectory),
                                            "*.ns4o;*.ns4n;*.ns4y");
    browser->launchAsync(
        FileBrowserComponent::openMode | FileBrowserComponent::canSelectFiles,
        [self = Component::SafePointer<Face>(this), gen = p.generation.load()](const FileChooser &fc) {
            if (self && self->p.generation == gen && fc.getResult() != File{})
                self->loadSectionFile(fc.getResult());
        });
}
