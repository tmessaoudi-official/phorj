// The Go bench server: net/http, encoding/json, database/sql over the cgo SQLite driver (the same C
// library every other server uses). Routes and bodies: ../routes.md.
//
// usage: http-bench-go -addr 127.0.0.1:18082 -db ../data/world.db   (GOMAXPROCS sets the cores used)
package main

import (
	"database/sql"
	"encoding/json"
	"flag"
	"log"
	"net/http"
	"runtime"
	"strconv"
	"strings"

	_ "github.com/mattn/go-sqlite3"
)

type message struct {
	Message string `json:"message"`
}

type world struct {
	ID           int `json:"id"`
	RandomNumber int `json:"randomNumber"`
}

func intParam(r *http.Request, name string, fallback, lo, hi int) int {
	n, err := strconv.Atoi(r.URL.Query().Get(name))
	if err != nil || n < lo || n > hi {
		return fallback
	}
	return n
}

func main() {
	addr := flag.String("addr", "127.0.0.1:18082", "listen address")
	path := flag.String("db", "data/world.db", "SQLite file")
	flag.Parse()

	db, err := sql.Open("sqlite3", "file:"+*path+"?mode=ro")
	if err != nil {
		log.Fatal(err)
	}
	// One connection per core, kept: the routes.md connection policy.
	db.SetMaxOpenConns(runtime.GOMAXPROCS(0))
	db.SetMaxIdleConns(runtime.GOMAXPROCS(0))
	stmt, err := db.Prepare("SELECT id, randomNumber FROM world WHERE id = ?")
	if err != nil {
		log.Fatal(err)
	}

	mux := http.NewServeMux()
	mux.HandleFunc("/plaintext", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "text/plain")
		w.Write([]byte("Hello, World!"))
	})
	mux.HandleFunc("/json", func(w http.ResponseWriter, r *http.Request) {
		body, _ := json.Marshal(message{Message: "Hello, World!"})
		w.Header().Set("Content-Type", "application/json")
		w.Write(body)
	})
	mux.HandleFunc("/cpu", func(w http.ResponseWriter, r *http.Request) {
		n, err := strconv.Atoi(r.URL.Query().Get("n"))
		if err != nil {
			n = 100
		}
		if n < 1 {
			n = 1
		} else if n > 1000 {
			n = 1000
		}
		var b strings.Builder
		b.WriteString("<table>")
		for i := 1; i <= n; i++ {
			b.WriteString("<tr><td>")
			b.WriteString(strconv.Itoa(i))
			b.WriteString("</td><td>")
			b.WriteString(strconv.Itoa((i * i) % 997))
			b.WriteString("</td></tr>")
		}
		b.WriteString("</table>")
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		w.Write([]byte(b.String()))
	})
	mux.HandleFunc("/db", func(w http.ResponseWriter, r *http.Request) {
		id := intParam(r, "id", 1, 1, 10000)
		var row world
		if err := stmt.QueryRow(id).Scan(&row.ID, &row.RandomNumber); err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		body, _ := json.Marshal(row)
		w.Header().Set("Content-Type", "application/json")
		w.Write(body)
	})
	mux.HandleFunc("/", func(w http.ResponseWriter, r *http.Request) {
		http.Error(w, "Not Found", http.StatusNotFound)
	})
	log.Fatal(http.ListenAndServe(*addr, mux))
}
