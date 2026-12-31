// Included inside Face::Library. Keep imported content separate from writable banks.
int importFilter = 0;
String importNote;
TextEditor inspector;
static int family(const String &kind) {
    if (kind == "Program" || kind == "Live") return 0;
    if (kind == "Keys" || kind == "Sample") return 2;
    return kind == "Info" ? 3 : 1;
}
static StringArray rowsForImport(const File &file) {
    StringArray lines;
    if (file.getSize() <= 8 * 1024 * 1024)
        file.readLines(lines);
    return lines;
}
static String displayName(const StringArray &r) {
    if (r[0] == "Live" && r[2] == "Live " + String(r[1].getTrailingIntValue() - 1))
        return "Live snapshot " + String(r[1].getTrailingIntValue());
    return r[2];
}
static String importName(const File &file) {
    for (auto &line : rowsForImport(file.getSiblingFile("import.tsv"))) {
        auto r = StringArray::fromTokens(line, "\t", "");
        if (r.size() >= 5 && r[3] == file.getFileName()) return displayName(r);
    }
    return file.getFileNameWithoutExtension();
}
static void soundKeys(const File &root, const File &index, std::set<String> &keys) {
    for (auto &line : rowsForImport(index)) {
        auto r = StringArray::fromTokens(line, "\t", "");
        if (r.size() != 3 || File::isAbsolutePath(r[2])) continue;
        auto f = root.getChildFile(r[2]);
        if (!f.isAChildOf(root) || !f.existsAsFile() || librarySize(f) != r[1].getLargeIntValue()) continue;
        auto id = String::toHexString((int)em_library_id(r[0].toRawUTF8())).paddedLeft('0', 8);
        keys.insert((f.hasFileExtension("npno") ? "P" : "S") + id);
    }
}
void populateImports(const String &current) {
    auto root = face.p.libraryPaths().root;
    if (root == File{}) return;
    const int kindFilter = page == manager ? importFilter : page == parts ? 1 : page == pianos || page == samples ? 2 : 0;
    std::set<String> keys;
    std::set<String> seen;
    if (kindFilter == 2 && page != manager)
        for (auto &e : items) seen.insert(e.file.getFullPathName());
    soundKeys(root, root.getChildFile("Ember Sounds.tsv"), keys);
    auto dirs = face.p.artistFolder().findChildFiles(File::findDirectories, false, "@*");
    dirs.sort();
    for (auto &dir : dirs) {
        auto lines = rowsForImport(dir.getChildFile("import.tsv"));
        if (lines.size() < 2) continue;
        auto source = importTitle(lines[0]);
        bool hidden = dir.getChildFile("hidden").existsAsFile();
        if (hidden && page != manager) continue;
        bool factory = source.startsWithIgnoreCase("Factory ") || source.startsWithIgnoreCase("Programs ");
        bool compilation = source.containsIgnoreCase("collection") || source.containsIgnoreCase("lofi");
        bool artist = !factory && !compilation && (source.containsIgnoreCase("signature") ||
            source.containsIgnoreCase("sound bank") || source.containsIgnoreCase("artist") ||
            rowsForImport(dir.getChildFile("sources.tsv")).joinIntoString(" ").containsIgnoreCase(".ns4pbundle"));
        if (page == artists && !artist) continue;
        auto own = keys;
        soundKeys(root, dir.getChildFile("instruments.tsv"), own);
        for (int i = 1; i < lines.size(); ++i) {
            auto r = StringArray::fromTokens(lines[i], "\t", "");
            if (r.size() < 5 || family(r[0]) != kindFilter || File::isAbsolutePath(r[3])) continue;
            const bool shared = kindFilter == 2 && r[3].startsWith("@library/");
            auto f = shared ? root.getChildFile(r[3].substring(9)) : dir.getChildFile(r[3]);
            if (shared ? !f.isAChildOf(root) : f.getParentDirectory() != dir) continue;
            if ((page == pianos && r[0] != "Keys") || (page == samples && r[0] != "Sample")) continue;
            if (page == parts && face.factorySection(f) != section) continue;
            if (kindFilter == 2 && page != manager && !seen.insert(f.getFullPathName()).second) continue;
            auto groupName = hidden ? "Hidden / " + source : source;
            if (page == banks)
                groupName = (r[0] == "Live" ? "Live snapshots / " : factory ? "" :
                    compilation ? "Collections / " : artist ? "Artist / " : "Imported / ") + source;
            if (kindFilter == 0 && r[1].containsChar(':'))
                groupName += "  /  " + r[1].substring(0, 1);
            if (r[0] == "Live")
                groupName += "  /  Live";
            if (kindFilter == 1)
                groupName += "  /  " + r[0];
            groups.addIfNotAlreadyThere(groupName);
            auto key = kindFilter == 0 ? face.artistKey(f) : String{};
            String missing;
            for (auto &ref : StringArray::fromTokens(r[5], ",", ""))
                if (ref.isNotEmpty() && !own.contains(ref)) {
                    if (missing.isNotEmpty()) missing << ", ";
                    char matched[256]{};
                    em_sound_name((uint32)ref.substring(1).getHexValue32(), ref.startsWithChar('P'), matched, sizeof(matched));
                    missing << (ref.startsWithChar('P') ? "Piano " : "Sample ")
                            << (matched[0] ? String::fromUTF8(matched) : ref.substring(1));
                }
            auto detail = missing.isNotEmpty() ? "Missing " + missing : r[4];
            if (!f.existsAsFile() || !librarySize(f)) detail = "Missing file";
            auto code = r[1];
            if (kindFilter == 1) code = r[0] + " " + code;
            auto name = displayName(r);
            items.push_back({name, groupName, code, (name + " " + lines[i] + " " + groupName + " " + detail).toLowerCase(),
                             f, page == parts ? (int)slots.size() + i : i, kindFilter == 2 && page != manager ? face.pianoFile(target) == f : key.isNotEmpty() && current == key, key, detail, dir});
        }
    }
}
void showImport(const File &dir, bool autoplay, int dropTarget) {
    auto lines = rowsForImport(dir.getChildFile("import.tsv"));
    lines.removeEmptyStrings();
    if (lines.size() < 2) return;
    int first = 4;
    for (int i = 1; i < lines.size(); ++i)
        first = jmin(first, family(lines[i].upToFirstOccurrenceOf("\t", false, false)));
    importFilter = first;
    populate(manager);
    for (auto &item : items) {
        if (item.collection != dir) continue;
        group = groups.indexOf(item.group);
        scroll(0, group - 1);
        filter();
        for (int i = 0; i < count(1); i++)
            if (items[hits[i]].file == item.file) { choice = i; break; }
        reveal();
        if (autoplay && lines.size() == 2 && !item.detail.startsWith("Missing ")) {
            if (dropTarget >= 0 && importFilter == 2) {
                close();
                face.syncEditor();
                face.recorded = false;
                face.chooseSound(dropTarget, item.file);
            } else apply();
        }
        return;
    }
}
void showInfo(const Entry &item) {
    auto txt = item.file.getSiblingFile(item.file.getFileName() + ".txt");
    if (!txt.existsAsFile() || txt.getSize() > 2 * 1024 * 1024) return;
    inspector.setReadOnly(true);
    inspector.setMultiLine(true, false);
    inspector.setPopupMenuEnabled(false);
    inspector.setColour(TextEditor::backgroundColourId, Colour(0xff181b20));
    inspector.setColour(TextEditor::textColourId, Colour(0xffe2e6ea));
    inspector.setColour(TextEditor::focusedOutlineColourId, Colours::transparentBlack);
    inspector.setFont(FontOptions("Consolas", 16.f, Font::plain));
    inspector.setBounds(116, 126, 968, 422);
    inspector.setText(txt.loadFileAsString(), false);
    inspector.setCaretPosition(0);
    search.setVisible(false);
    addAndMakeVisible(inspector);
    inspector.toFront(true);
    repaint();
}
void hideInfo() {
    inspector.setVisible(false);
    search.setVisible(true);
    repaint();
}
void applyImport(const Entry &item) {
    if (importFilter == 3) return showInfo(item);
    close();
    if (importFilter == 1) return face.loadSectionFile(item.file);
    if (face.p.programReady()) {
        face.syncEditor();
        face.recorded = false;
        face.chooseSound(item.file.hasFileExtension("npno") ? face.pnoLayer : face.synUI(), item.file);
    }
}
