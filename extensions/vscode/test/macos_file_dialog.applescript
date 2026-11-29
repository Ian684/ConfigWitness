on run argv
    set operation to item 1 of argv
    set target to item 2 of argv
    set actionLabel to item 3 of argv
    my declineRunnerNetworkPrompt()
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
            set cancelButton to my findButton(nativePanel, {"Cancel"})
            if cancelButton is missing value then error "The native panel has no Cancel button"
            click cancelButton
            return "cancelled"
        end if
        if operation is "save" then
            set targetName to my lastPathComponent(target)
            set targetFolder to text 1 thru ((length of target) - (length of targetName) - 1) of target
            my goToLocation(targetFolder)
            delay 0.5
            set nativePanel to my findPanel(appProcess)
            set nameField to my findSaveNameField(nativePanel)
            if nameField is missing value then error "The native save panel has no filename field"
            set value of attribute "AXFocused" of nameField to true
            keystroke "a" using command down
            my replaceClipboard(targetName)
            keystroke "v" using command down
            delay 0.3
            if value of nameField is not targetName then error "The native save filename did not match"
        else if operation is "open" then
            my goToLocation(target)
        else
            error "Unknown native panel operation"
        end if
    end tell
    delay 0.5
    set nativePanel to my findPanel(appProcess)
    if nativePanel is missing value then return "accepted-with-keyboard"
    tell application "System Events"
        if operation is "open" then
            set labels to {actionLabel, "Open"}
        else
            set labels to {"Save"}
        end if
        set confirmButton to my findButton(nativePanel, labels)
        if confirmButton is missing value then error "The native panel has no matching Open or Save button"
        click confirmButton
        return "accepted-with-native-button"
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

on findButton(panel, labels)
    tell application "System Events"
        repeat with candidate in (entire contents of panel)
            try
                if role of candidate is "AXButton" and labels contains (name of candidate) then return contents of candidate
            end try
        end repeat
    end tell
    return missing value
end findButton

on findSaveNameField(panel)
    tell application "System Events"
        repeat with fieldRef in (entire contents of panel)
            try
                if role of fieldRef is "AXTextField" and (name of fieldRef) is not "Search" then return contents of fieldRef
            end try
        end repeat
    end tell
    return missing value
end findSaveNameField

on goToLocation(target)
    tell application "System Events"
        keystroke "g" using {command down, shift down}
        delay 0.4
        my replaceClipboard(target)
        keystroke "v" using command down
        delay 0.4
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

on declineRunnerNetworkPrompt()
    tell application "System Events"
        repeat with appProcess in application processes
            try
                if {"CoreServicesUIAgent", "UserNotificationCenter", "NotificationCenter", "SecurityAgent", "ControlCenter", "Code", "localnetworkd"} contains (name of appProcess) then
                    repeat with promptWindow in windows of appProcess
                        set runnerPrompt to false
                        repeat with itemRef in (entire contents of promptWindow)
                            try
                                if role of itemRef is "AXStaticText" then
                                    set promptText to value of itemRef as text
                                    if promptText contains "hosted-compute-" and promptText contains "find devices on local networks" then set runnerPrompt to true
                                end if
                            end try
                        end repeat
                        if runnerPrompt then
                            set denyButton to my findButton(promptWindow, {"Don’t Allow", "Don't Allow"})
                            if denyButton is missing value then error "The runner consent prompt has no denial button"
                            click denyButton
                            return
                        end if
                    end repeat
                end if
            end try
        end repeat
    end tell
end declineRunnerNetworkPrompt

on replaceClipboard(textValue)
    set the clipboard to textValue as text
end replaceClipboard
