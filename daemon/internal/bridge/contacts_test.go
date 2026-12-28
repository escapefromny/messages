package bridge

import (
	"testing"

	"github.com/escapefromny/messages/daemon/internal/api"
)

func TestFilterContactsMatchesNameAndDigits(t *testing.T) {
	contacts := []api.Contact{
		{ID: "1", Name: "Sam (Samuel) Gordon", Phone: "+15035550166", FormattedPhone: "(503) 555-0166"},
		{ID: "2", Name: "Irene Cole", Phone: "+19715550191", FormattedPhone: "(971) 555-0191"},
	}

	got := filterContacts(contacts, "samuel")
	if len(got) != 1 || got[0].ID != "1" {
		t.Fatalf("name query got %+v", got)
	}
	got = filterContacts(contacts, "555-0191")
	if len(got) != 1 || got[0].ID != "2" {
		t.Fatalf("digit query got %+v", got)
	}
	if len(filterContacts(contacts, "")) != 2 {
		t.Fatal("empty query should return all contacts")
	}
}
