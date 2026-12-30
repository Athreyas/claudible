import json, os, sys
home, key, *dirs = sys.argv[1:]
json.dump({"hasCompletedOnboarding": True, "theme": "dark", "customApiKeyResponses": {"approved": [key[-20:]], "rejected": []}, "projects": {d: {"hasTrustDialogAccepted": True, "hasCompletedProjectOnboarding": True} for d in dirs}}, open(home + "/.claude.json", "w"))
