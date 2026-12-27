---
name: documents
description: Create a Markdown, DOCX, or PDF file from what the user asked to write.
tools: create_document, read_file, write_file
---

Confirm the target path and format if the user did not name them.
Write the document with create_document. Use the user's language for the body.
Afterward, report the absolute path and the format. Do not claim a file exists unless the tool said it was created.
