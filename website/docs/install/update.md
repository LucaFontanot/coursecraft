---
title: Update CourseCraft
description: How CourseCraft checks for new versions, how to update it on macOS, Windows and Linux, and how to go back to an earlier version safely.
---

# Update CourseCraft

CourseCraft looks for a new version each time it starts, and asks before it changes anything. To check yourself, choose **Help > Check for Updates**.

## Install an update

What happens next depends on your copy:

| Your copy | What to do |
|---|---|
| macOS | Choose **Update and Restart**. |
| Linux, AppImage or archive | Choose **Update and Restart**. |
| Windows, installed | Download the new `-setup.exe` that CourseCraft offers and run it. It replaces the old version. |
| Windows, portable | Download the new `-portable.zip` and unpack it over the old folder. `CourseCraftData`, with your settings, stays. |

Save your work first: the update restarts the app. Before **Update and Restart** replaces anything, CourseCraft checks the download against the fingerprints published with the release.

If CourseCraft can’t replace its own files, it gives you the download link instead. On a Mac, check that the app is in Applications. On Linux, check that you can write to its folder.

Your settings and projects stay as they are.

## Turn off the check

Open **File > Preferences > General** and clear **Check for updates automatically**. The check asks GitHub for the newest version and sends no personal data.

## Go back to an earlier version

The [download page](/download#versions) keeps every earlier version.

::: warning Copy your projects first
A project always opens in a newer version than the one that saved it. The other way round may not work, so make a copy before you go back.
:::

- **macOS and Linux:** replace the app with the earlier one, the same way you installed it.
- **Windows:** run the installer of the earlier version, or unpack its portable copy into a new folder.

You may also want to turn off the automatic check, or CourseCraft will offer you the newer version again.
