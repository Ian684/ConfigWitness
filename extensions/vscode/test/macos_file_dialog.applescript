on run argv
    set operation to item 1 of argv
    set target to item 2 of argv
    set actionLabel to item 3 of argv
    tell application "System Events"
        set appProcess to first application process whose frontmost is true
        if bundle identifier of appProcess is not "com.microsoft.VSCode" then return "editor-not-frontmost"
    end tell
    set nativePanel to my findPanel(appProcess)
    if nativePanel is missing value then
        if operation is "probe" then return "no-native-dialog"
        error "The native panel is no longer visible"
    end if
    if operation is "probe" then return "native-dialog"
    tell application "System Events"
        if operation is "cancel" then
            click first button of nativePanel whose name is "Cancel"
            return "cancelled"
        end if
        if operation is "save" then
            keystroke "a" using command down
            my replaceClipboard(target)
            keystroke "v" using command down
        else if operation is "open" then
            keystroke "g" using {command down, shift down}
            delay 0.4
            my replaceClipboard(target)
            keystroke "v" using command down
            delay 0.4
            key code 36
        else
            error "Unknown native panel operation"
        end if
    end tell
    delay 0.5
    set nativePanel to my findPanel(appProcess)
    if nativePanel is missing value then return "accepted-with-keyboard"
    tell application "System Events"
        repeat with candidate in buttons of nativePanel
            set buttonName to name of candidate
            if buttonName is actionLabel or (operation is "open" and buttonName is "Open") or (operation is "save" and buttonName is "Save") then
                click candidate
                return "accepted-with-native-button"
            end if
        end repeat
        error "The native panel has no matching Open or Save button"
    end tell
end run

on findPanel(appProcess)
    tell application "System Events"
        tell appProcess
            if (count of windows) is 0 then return missing value
            set frontWindow to window 1
            if (count of sheets of frontWindow) > 0 then return sheet 1 of frontWindow
            if (value of attribute "AXSubrole" of frontWindow) is "AXDialog" then return frontWindow
        end tell
    end tell
    return missing value
end findPanel

on replaceClipboard(textValue)
    set the clipboard to textValue as text
end replaceClipboard
