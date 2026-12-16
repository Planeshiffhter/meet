# Deliver a meeting summary

Open **Summary → Webhook**. Choose a format, enter its HTTPS URL, and review the destination host. Edit the title and summary to remove anything the recipient should not receive. Select **Send summary** once. Changing the format clears the URL. Closing the dialog discards the draft and URL.

The generic format sends a JSON object with two fields. For example, a test meeting can produce the following request body.

```json
{
  "meetingTitle": "Project review",
  "summaryMarkdown": "## Decisions\nShip on Tuesday."
}
```

Meet sends the preview only. It stores no endpoint and follows no redirects. Treat the URL as a secret. A timeout can occur after delivery, so check the destination before sending again. An HTTP success confirms that the receiver accepted the request. Check downstream workflows separately.

## Selecting a destination

| Destination | Setup and mapping | Considerations |
| --- | --- | --- |
| Slack | Choose **Slack incoming webhook** and paste the URL for the intended channel. The title and summary are combined as plain text, separated by two newlines. | Verify the channel in Slack before sending. This format disables link and media previews and limits messages to 3,000 characters. No workspace token or channel discovery is required. |
| Notion | Choose **Generic JSON** and use a trusted workflow endpoint. In that workflow, map `meetingTitle` to the page title and split `summaryMarkdown` into supported paragraph blocks. | A direct connector needs an authorized integration, a shared target page or database, and handling for block limits. Keep the Notion credential in the workflow. |
| CRM | Choose **Generic JSON**. Configure the receiver to create a note with the supplied title and body on a record you select in the workflow. | Direct delivery needs vendor-specific authorization, object selection, and duplicate protection. The title alone cannot identify a contact or account reliably. |

Only Slack has a dedicated format. A generic receiver must authenticate requests and constrain its actions. Use synthetic content when testing a new workflow.
