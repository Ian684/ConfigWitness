on run argv
    set operation to item 1 of argv
    set target to item 2 of argv
    tell application "System Events"
        if not (exists first application process whose bundle identifier is "com.microsoft.VSCode") then return "editor-not-running"
        set appProcess to first application process whose bundle identifier is "com.microsoft.VSCode"
    end tell
    set nativePanel to my findPanel(appProcess)
    if nativePanel is missing value then
        if operation is "probe" then return "no-native-dialog"
        error "The native panel is no longer visible"
    end if
    if operation is "probe" then return "native-dialog"
    tell application "System Events"
        set frontmost of appProcess to true
        if operation is "cancel" then
            key code 53
        else if operation is "confirm" then
            key code 36
        else if operation is "save" then
            set targetName to my lastPathComponent(target)
            set targetFolder to text 1 thru ((length of target) - (length of targetName) - 1) of target
            my goToLocation(targetFolder)
            delay 0.5
            keystroke "a" using command down
            my replaceClipboard(targetName)
            keystroke "v" using command down
        else if operation is "open" then
            my goToLocation(target)
        else
            error "Unknown native panel operation"
        end if
    end tell
    return "applied-native-keystroke"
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

on goToLocation(target)
    tell application "System Events"
        keystroke "g" using {command down, shift down}
        delay 0.8
        my replaceClipboard(target)
        keystroke "v" using command down
        delay 0.8
        key code 36
    end tell
end goToLocation

on lastPathComponent(target)
    set previousDelimiters to AppleScript's text item delimiters
    set AppleScript's text item delimiters to "/"
    set leafName to last text item of target
    set AppleScript's text item delimiters to previousDelimiters
    return leafName
end lastPathComponent

on replaceClipboard(textValue)
    set the clipboard to textValue as text
end replaceClipboard
