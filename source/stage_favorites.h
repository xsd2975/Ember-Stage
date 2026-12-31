// Included in Face. References only, never a copy of a program or its samples.
// All file operations run on the editor thread, not during audio processing.
struct PresetCatalog {
    StringArray stars, files;
    using Lists = std::map<String, StringArray>;
    Lists lists;
    File file;
    Time modified;
    explicit PresetCatalog(File f) : file(f) { read(); }
    bool read() {
        auto stamp = file.getLastModificationTime();
        Lists nextLists;
        StringArray nextStars, nextFiles;
        if (file.existsAsFile()) {
            auto xml = file.getSize() <= 4 * 1024 * 1024 ? XmlDocument::parse(file) : nullptr;
            if (!xml || !xml->hasTagName("EmberCatalog") || xml->getIntAttribute("version") != 1)
                return false;
            for (auto *item : xml->getChildIterator()) {
                auto key = item->getStringAttribute("key");
                if (key.isEmpty())
                    return false;
                if (item->hasTagName("Collection") && item->getStringAttribute("name").isNotEmpty())
                    nextLists[item->getStringAttribute("name")].addIfNotAlreadyThere(key);
                else if (item->hasTagName("Star"))
                    nextStars.addIfNotAlreadyThere(key);
                else if (item->hasTagName("File") && File::isAbsolutePath(key) && key.endsWithIgnoreCase(".emberpreset"))
                    nextFiles.addIfNotAlreadyThere(key);
                else
                    return false;
            }
        }
        lists = std::move(nextLists);
        stars = std::move(nextStars);
        files = std::move(nextFiles);
        modified = stamp;
        return true;
    }
    bool refresh() { return modified != file.getLastModificationTime() && read(); }
    enum Change { mark, unmark, remember, forget, includeKey, excludeKey };
    Result change(Change op, String key, String list = {}, String moveFrom = {}) {
        InterProcessLock lock("EmberStagePresetCatalog");
        InterProcessLock::ScopedLockType guard(lock);
        if (!guard.isLocked() || !read())
            return Result::fail("Could not read the preset catalog. No changes were made.");
        auto s = stars, f = files;
        auto next = lists;
        if (op == includeKey && list.isNotEmpty() && moveFrom.isNotEmpty()) {
            if (moveFrom == "Favorites") s.removeString(key);
            else if (moveFrom == "User") f.removeString(key.substring(5));
            else if (moveFrom.startsWith("My / ")) {
                auto source = moveFrom.substring(5);
                if (source == list) return Result::fail("Choose a different destination.");
                next[source].removeString(key);
                if (next[source].isEmpty()) next.erase(source);
            }
        }
        if (op == includeKey && list.isNotEmpty())
            next[list].addIfNotAlreadyThere(key);
        else if (op == excludeKey && list.isNotEmpty()) {
            next[list].removeString(key);
            if (next[list].isEmpty()) next.erase(list);
        } else if (op == includeKey || op == excludeKey)
            return Result::fail("Choose a collection name.");
        else if (op == mark)
            s.addIfNotAlreadyThere(key);
        else if (op == unmark)
            s.removeString(key);
        else if (op == remember)
            f.addIfNotAlreadyThere(key);
        else {
            f.removeString(key);
            s.removeString("file:" + key);
        }
        if (s == stars && f == files && next == lists)
            return Result::ok();
        XmlElement xml("EmberCatalog");
        xml.setAttribute("version", 1);
        for (auto &k : s)
            xml.createNewChildElement("Star")->setAttribute("key", k);
        for (auto &k : f)
            xml.createNewChildElement("File")->setAttribute("key", k);
        for (auto &[name, entries] : next)
            for (auto &k : entries) {
                auto *node = xml.createNewChildElement("Collection");
                node->setAttribute("name", name);
                node->setAttribute("key", k);
            }
        TemporaryFile tmp(file);
        if (file.getParentDirectory().createDirectory().failed() || !xml.writeTo(tmp.getFile()) ||
            tmp.getFile().getSize() > 4 * 1024 * 1024 || !tmp.overwriteTargetFileWithTemporary())
            return Result::fail("Could not save the preset catalog.");
        lists = std::move(next);
        stars = std::move(s);
        files = std::move(f);
        modified = file.getLastModificationTime();
        return Result::ok();
    }
};
static File catalogFile() {
#ifdef EMBER_PANEL_TEST
    return Piano::bankFile().withFileExtension("catalog.xml");
#else
    return Piano::bankFile().getSiblingFile("Preset Catalog.xml");
#endif
}
PresetCatalog catalog{catalogFile()};
double catalogPoll = 0.;
static String userKey(const File &f) { return "file:" + f.getFullPathName(); }
String artistKey(const File &f) const {
    return "artist:" + f.getRelativePathFrom(p.artistFolder()).replaceCharacter('\\', '/');
}
String bankKey(int i) const {
    auto &b = bankEntries[i];
    if (b.patch.data.isEmpty())
        return artistKey(File(b.patch.path));
    return "bank:" + b.identity;
}
String presetKey() const {
    if (!p.programReady() || p.liveSlot >= 0)
        return {};
    const auto user = p.userPreset();
    if (user.isNotEmpty())
        return "file:" + user;
    if (p.presetIndex >= 0)
        return "combo:" + String(p.presetIndex.load());
    auto path = p.artistPath();
    if (path.isEmpty())
        return {};
    const int pos = p.bankHint.load() >= 0 ? p.bankHint.load() : bankSlot;
    if (isPositiveAndBelow(pos, (int)bankEntries.size())) {
        const auto &patch = bankEntries[pos].patch;
        if (!patch.data.isEmpty() && patch.path == path && patch.name == p.currentPreset())
            return bankKey(pos);
    }
    return artistKey(File(path));
}
static void starIcon(Graphics &g, Rectangle<float> r, bool on, bool hot = false) {
    Path star;
    star.addStar(r.getCentre(), 5, 4.65f, 9.4f);
    g.setColour(Colour(on || hot ? 0xffffc45e : 0xff89949f));
    if (on)
        g.fillPath(star);
    g.strokePath(star, PathStrokeType(1.35f, PathStrokeType::curved));
}
bool starPreset(String key) {
    if (key.isEmpty()) {
        flash("FAVORITES", "Save the Program first");
        return false;
    }
    const bool on = !catalog.stars.contains(key);
    auto result = catalog.change(on ? PresetCatalog::mark : PresetCatalog::unmark, key);
    if (result.failed()) {
        presetResult(result);
        return false;
    }
    repaint();
    return true;
}
void presetFile(const File &file, bool save) {
    auto result = save ? p.savePreset(file) : p.openPreset(file);
    if (result.wasOk()) {
        bankSlot = -1;
        libraryView.leaveCollection();
        if (file.hasFileExtension("emberpreset"))
            result = catalog.change(PresetCatalog::remember, file.getFullPathName());
    }
    presetResult(result);
}
